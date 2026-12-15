use super::{
    script::ScriptStep,
    workflow::{WorkflowStep, EXPECT_WINDOW_LIMIT},
    Command, SessionEvent, SessionId,
};
use crate::{
    config::LogConfig,
    log::{Dir, LogSink},
    protocol::{
        xmodem::{BlockSize, Xmodem1k},
        FileTransfer, XferError,
    },
    transport::Transport,
};
use chrono::Local;
use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub(super) const TIMEOUT: Duration = Duration::from_millis(10);
const READ_SIZE: usize = 4096;
const RECONNECT_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct Flags {
    pub cancel: AtomicBool,
    pub close: AtomicBool,
}

pub(super) struct Emitter {
    id: SessionId,
    tx: mpsc::Sender<SessionEvent>,
    pending_rx: Arc<AtomicUsize>,
    wake: Arc<dyn Fn() + Send + Sync>,
    rx_overflow: AtomicBool,
}
impl Emitter {
    pub fn new(
        id: SessionId,
        tx: mpsc::Sender<SessionEvent>,
        pending_rx: Arc<AtomicUsize>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            id,
            tx,
            pending_rx,
            wake,
            rx_overflow: AtomicBool::new(false),
        }
    }
    fn emit(&self, event: SessionEvent) {
        if self.tx.send(event).is_ok() {
            (self.wake)();
        }
    }
    fn error(&self, message: impl Into<String>) {
        self.emit(SessionEvent::Error {
            id: self.id,
            msg: message.into(),
        });
    }
    fn receive(&self, data: &[u8], ts: chrono::DateTime<Local>) {
        // Bound queued UI data as well as the rendered ring; logging continues losslessly.
        if self
            .pending_rx
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 512).then_some(n + 1)
            })
            .is_err()
        {
            if !self.rx_overflow.swap(true, Ordering::Relaxed) {
                self.error("界面接收队列已满，部分数据显示被丢弃");
            }
            return;
        }
        self.rx_overflow.store(false, Ordering::Relaxed);
        if self
            .tx
            .send(SessionEvent::Rx {
                id: self.id,
                data: data.to_vec(),
                ts,
            })
            .is_ok()
        {
            (self.wake)();
        } else {
            self.pending_rx.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

struct Worker {
    commands: mpsc::Receiver<Command>,
    flags: Arc<Flags>,
    events: Emitter,
    port_name: String,
    log: Option<LogSink>,
    deferred: VecDeque<Command>,
    periodic: Option<Periodic>,
    script: Option<Script>,
    workflow: Option<Workflow>,
}

struct Periodic {
    data: Vec<u8>,
    interval: Duration,
    last: Instant,
}

struct Script {
    steps: std::vec::IntoIter<ScriptStep>,
    wait: Option<(Instant, Duration)>,
}

struct Workflow {
    steps: VecDeque<WorkflowStep>,
    firmware: Option<PathBuf>,
    last_send: Option<Vec<u8>>,
    delay: Option<(Instant, Duration)>,
    expect: Option<ExpectState>,
}

struct ExpectState {
    pattern: String,
    regex: regex::Regex,
    interval: Option<Duration>,
    timeout: Option<Duration>,
    started: Instant,
    last_interval: Instant,
    window: Vec<u8>,
}
pub(super) fn run(
    mut open: impl FnMut() -> io::Result<Box<dyn Transport>>,
    port_name: String,
    auto_reconnect: bool,
    commands: mpsc::Receiver<Command>,
    flags: Arc<Flags>,
    events: Emitter,
) {
    let mut w = Worker {
        commands,
        flags,
        events,
        port_name,
        log: None,
        deferred: VecDeque::new(),
        periodic: None,
        script: None,
        workflow: None,
    };
    let id = w.events.id;
    let mut reconnecting = false;
    while !w.flags.close.load(Ordering::Relaxed) {
        let mut transport = match open().and_then(|mut t| {
            t.set_timeout(TIMEOUT)?;
            Ok(t)
        }) {
            Ok(transport) => transport,
            Err(_) if reconnecting => {
                if !w.wait_to_reopen() {
                    break;
                }
                continue;
            }
            Err(e) => {
                w.events.error(format!("无法打开串口：{e}"));
                break;
            }
        };
        if w.flags.close.load(Ordering::Relaxed) {
            break;
        }
        if reconnecting {
            w.with_log(|log| log.event("已重连", Local::now()));
            w.restart_periodic_timer();
            w.events.emit(SessionEvent::Reconnected { id });
        } else {
            w.events.emit(SessionEvent::Opened { id });
        }
        let result = w.run(transport.as_mut());
        drop(transport);
        let Err(e) = result else { break };
        if w.flags.close.load(Ordering::Relaxed) {
            break;
        }
        w.with_log(|log| log.event(&format!("串口断开：{e}"), Local::now()));
        w.stop_script();
        w.fail_workflow("串口断开，工作流已中止");
        if !auto_reconnect {
            w.events.error(format!("串口断开：{e}"));
            break;
        }
        reconnecting = true;
        w.events.emit(SessionEvent::Reconnecting {
            id,
            msg: format!("串口断开，正在重连：{e}"),
        });
        if !w.wait_to_reopen() {
            break;
        }
    }
    w.with_log(|log| log.finish(Local::now()));
    w.events.emit(SessionEvent::Closed { id });
}

fn is_disconnect(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(
        e.kind(),
        BrokenPipe
            | ConnectionAborted
            | ConnectionReset
            | NotConnected
            | UnexpectedEof
            | NotFound
            | NotADirectory
            | PermissionDenied
    ) || if cfg!(windows) {
        // Access denied (usbser/CH340 reset), invalid handle, device/driver failure,
        // semaphore timeout, no such device, aborted I/O, vanished USB device.
        matches!(
            e.raw_os_error(),
            Some(
                5 | 6 | 21 | 22 | 23 | 31 | 55 | 121 | 433 | 995 | 1117 | 1167 | 1232 | 1617 | 4319
            )
        )
    } else {
        // EIO, ENXIO, ENODEV: unplugged tty/USB serial device.
        matches!(e.raw_os_error(), Some(5 | 6 | 19))
    }
}

fn with_log(
    log: &mut Option<LogSink>,
    events: &Emitter,
    f: impl FnOnce(&mut LogSink) -> io::Result<()>,
) {
    if let Some(Err(e)) = log.as_mut().map(f) {
        *log = None;
        events.error(format!("日志写入失败：{e}"));
        events.emit(SessionEvent::LogChanged {
            id: events.id,
            enabled: false,
        });
    }
}

impl Worker {
    fn with_log(&mut self, f: impl FnOnce(&mut LogSink) -> io::Result<()>) {
        with_log(&mut self.log, &self.events, f);
    }
    fn set_log(&mut self, cfg: Option<LogConfig>) {
        self.with_log(|log| log.finish(Local::now()));
        self.log = cfg.and_then(|cfg| match LogSink::open(&cfg, &self.port_name) {
            Ok(log) => Some(log),
            Err(e) => {
                self.events.error(format!("无法打开日志：{e}"));
                None
            }
        });
        self.events.emit(SessionEvent::LogChanged {
            id: self.events.id,
            enabled: self.log.is_some(),
        });
    }
    fn wait_to_reopen(&mut self) -> bool {
        let started = Instant::now();
        loop {
            if self.flags.close.load(Ordering::Relaxed) {
                return false;
            }
            let Some(remaining) = RECONNECT_INTERVAL.checked_sub(started.elapsed()) else {
                return true;
            };
            let command = self
                .deferred
                .pop_front()
                .map_or_else(|| self.commands.recv_timeout(remaining), Ok);
            match command {
                Err(mpsc::RecvTimeoutError::Timeout) => return true,
                Ok(Command::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Ok(Command::SetLog(cfg)) => self.set_log(cfg),
                Ok(Command::SetPeriodic(cfg)) => self.set_periodic(cfg),
                Ok(Command::StartTransfer { .. }) => {
                    self.events.emit(SessionEvent::TransferFailed {
                        id: self.events.id,
                        msg: "串口断开，无法开始传输".into(),
                    });
                }
                Ok(Command::Send(_) | Command::RunScript(_) | Command::RunWorkflow { .. }) => {
                    self.events.error("串口正在重连，未发送命令");
                }
                Ok(Command::StopScript) => {}
                Ok(Command::StopWorkflow) => self.stop_workflow(),
                Ok(Command::CancelTransfer) => {}
            }
        }
    }

    fn set_periodic(&mut self, cfg: Option<(Vec<u8>, Duration)>) {
        self.periodic = cfg
            .filter(|(data, _)| !data.is_empty())
            .map(|(data, interval)| Periodic {
                data,
                interval: interval.max(Duration::from_millis(10)),
                last: Instant::now(),
            });
    }

    fn restart_periodic_timer(&mut self) {
        if let Some(periodic) = &mut self.periodic {
            periodic.last = Instant::now();
        }
    }

    fn script_running(&self, running: bool) {
        self.events.emit(SessionEvent::ScriptRunning {
            id: self.events.id,
            running,
        });
    }

    fn stop_script(&mut self) {
        if self.script.take().is_some() {
            self.script_running(false);
        }
    }

    fn workflow_running(&self, running: bool) {
        self.events.emit(SessionEvent::WorkflowRunning {
            id: self.events.id,
            running,
        });
    }

    fn workflow_step(&self, msg: impl Into<String>) {
        self.events.emit(SessionEvent::WorkflowStep {
            id: self.events.id,
            msg: msg.into(),
        });
    }

    fn stop_workflow(&mut self) {
        if self.workflow.take().is_some() {
            self.flags.cancel.store(true, Ordering::Relaxed);
            self.workflow_running(false);
        }
    }

    fn fail_workflow(&mut self, msg: impl Into<String>) {
        if self.workflow.take().is_some() {
            let msg = msg.into();
            self.events.emit(SessionEvent::WorkflowFailed {
                id: self.events.id,
                msg,
            });
            self.workflow_running(false);
        }
    }

    fn finish_workflow(&mut self) {
        if self.workflow.take().is_some() {
            self.events
                .emit(SessionEvent::WorkflowDone { id: self.events.id });
            self.workflow_running(false);
        }
    }

    fn start_workflow(&mut self, steps: Vec<WorkflowStep>, firmware: Option<PathBuf>) {
        self.stop_script();
        self.stop_workflow();
        self.flags.cancel.store(false, Ordering::Relaxed);
        if steps.is_empty() {
            return;
        }
        self.workflow = Some(Workflow {
            steps: steps.into(),
            firmware,
            last_send: None,
            delay: None,
            expect: None,
        });
        self.workflow_running(true);
        self.workflow_step("工作流已启动");
    }

    fn send(&mut self, t: &mut dyn Transport, data: Vec<u8>) -> io::Result<()> {
        match t.write_all(&data) {
            Ok(()) => transmit(&mut self.log, &self.events, data, false),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                self.events.error(format!("串口发送超时：{e}"));
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    fn feed_workflow_rx(&mut self, data: &[u8]) {
        let Some(workflow) = &mut self.workflow else {
            return;
        };
        let Some(expect) = &mut workflow.expect else {
            return;
        };
        expect.window.extend_from_slice(data);
        if expect.window.len() > EXPECT_WINDOW_LIMIT {
            let overflow = expect.window.len() - EXPECT_WINDOW_LIMIT;
            expect.window.drain(..overflow);
        }
    }

    fn scheduled(&mut self, t: &mut dyn Transport) -> io::Result<()> {
        if let Some(periodic) = self
            .periodic
            .as_mut()
            .filter(|p| p.last.elapsed() >= p.interval)
        {
            periodic.last = Instant::now();
            let data = periodic.data.clone();
            self.send(t, data)?;
        }
        // Bound even a large script to one step per receive loop.
        if let Some(script) = &mut self.script {
            if script
                .wait
                .is_some_and(|(started, delay)| started.elapsed() < delay)
            {
                return Ok(());
            }
            script.wait = None;
            match script.steps.next() {
                Some(ScriptStep::Send(data)) => self.send(t, data)?,
                Some(ScriptStep::Delay(delay)) => script.wait = Some((Instant::now(), delay)),
                None => self.stop_script(),
            }
        }
        self.advance_workflow(t)?;
        Ok(())
    }

    fn advance_workflow(&mut self, t: &mut dyn Transport) -> io::Result<()> {
        loop {
            if self.workflow.is_none() {
                return Ok(());
            }
            if self.workflow.as_ref().is_some_and(|w| {
                w.delay
                    .is_some_and(|(started, delay)| started.elapsed() < delay)
            }) {
                return Ok(());
            }
            if let Some(workflow) = self.workflow.as_mut() {
                workflow.delay = None;
            }

            if self.workflow.as_ref().is_some_and(|w| w.expect.is_some()) {
                match self.poll_expect(t)? {
                    ExpectPoll::Waiting => return Ok(()),
                    ExpectPoll::Matched => {
                        self.workflow_step("应答已匹配");
                        continue;
                    }
                    ExpectPoll::Failed(msg) => {
                        self.fail_workflow(msg);
                        return Ok(());
                    }
                }
            }

            let next = self.workflow.as_mut().and_then(|w| w.steps.pop_front());
            let Some(step) = next else {
                self.finish_workflow();
                return Ok(());
            };
            match step {
                WorkflowStep::Send(data) => {
                    self.workflow_step(format!("发送 {} 字节", data.len()));
                    if let Some(workflow) = self.workflow.as_mut() {
                        workflow.last_send = Some(data.clone());
                    }
                    self.send(t, data)?;
                }
                WorkflowStep::Delay(delay) => {
                    self.workflow_step(format!("等待 {} ms", delay.as_millis()));
                    if let Some(workflow) = self.workflow.as_mut() {
                        workflow.delay = Some((Instant::now(), delay));
                    }
                    return Ok(());
                }
                WorkflowStep::Expect {
                    pattern,
                    regex,
                    interval,
                    timeout,
                } => {
                    let detail = match (interval, timeout) {
                        (Some(i), Some(t)) => {
                            format!("interval={}ms timeout={}ms", i.as_millis(), t.as_millis())
                        }
                        (Some(i), None) => format!("interval={}ms", i.as_millis()),
                        (None, Some(t)) => format!("timeout={}ms", t.as_millis()),
                        (None, None) => "直到匹配或停止".into(),
                    };
                    self.workflow_step(format!("等待匹配 /{pattern}/ ({detail})"));
                    let now = Instant::now();
                    if let Some(workflow) = self.workflow.as_mut() {
                        workflow.expect = Some(ExpectState {
                            pattern,
                            regex,
                            interval,
                            timeout,
                            started: now,
                            last_interval: now,
                            window: Vec::new(),
                        });
                    }
                    return Ok(());
                }
                WorkflowStep::Xmodem { block_size } => {
                    let Some(path) = self.workflow.as_ref().and_then(|w| w.firmware.clone()) else {
                        self.fail_workflow("工作流缺少固件路径");
                        return Ok(());
                    };
                    self.workflow_step(format!("开始 Xmodem：{}", path.display()));
                    let started = Instant::now();
                    let ok = self.transfer(t, &path, block_size)?;
                    self.restart_periodic_timer();
                    if let Some(workflow) = self.workflow.as_mut() {
                        if let Some((clock, _)) = workflow.delay.as_mut() {
                            *clock += started.elapsed();
                        }
                    }
                    if !ok {
                        self.fail_workflow("Xmodem 传输失败");
                        return Ok(());
                    }
                    self.workflow_step("Xmodem 传输完成");
                }
            }
        }
    }

    fn poll_expect(&mut self, t: &mut dyn Transport) -> io::Result<ExpectPoll> {
        let resend = {
            let Some(workflow) = self.workflow.as_mut() else {
                return Ok(ExpectPoll::Waiting);
            };
            let Some(expect) = workflow.expect.as_mut() else {
                return Ok(ExpectPoll::Waiting);
            };
            if expect
                .timeout
                .is_some_and(|timeout| expect.started.elapsed() >= timeout)
            {
                let pattern = expect.pattern.clone();
                workflow.expect = None;
                return Ok(ExpectPoll::Failed(format!("等待匹配 /{pattern}/ 超时")));
            }
            if expect
                .regex
                .is_match(&String::from_utf8_lossy(&expect.window))
            {
                workflow.expect = None;
                return Ok(ExpectPoll::Matched);
            }
            if expect
                .interval
                .is_some_and(|interval| expect.last_interval.elapsed() >= interval)
            {
                expect.last_interval = Instant::now();
                workflow.last_send.clone()
            } else {
                None
            }
        };
        if let Some(data) = resend {
            self.workflow_step(format!("重发 {} 字节", data.len()));
            self.send(t, data)?;
        }
        Ok(ExpectPoll::Waiting)
    }

    fn run(&mut self, t: &mut dyn Transport) -> io::Result<()> {
        let mut buf = [0; READ_SIZE];
        while !self.flags.close.load(Ordering::Relaxed) {
            // Process a bounded batch so busy TX does not starve RX.
            for _ in 0..32 {
                if self.flags.close.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let cmd = match self
                    .deferred
                    .pop_front()
                    .map_or_else(|| self.commands.try_recv(), Ok)
                {
                    Ok(cmd) => cmd,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                };
                match cmd {
                    Command::Close => return Ok(()),
                    Command::Send(data) => self.send(t, data)?,
                    Command::SetLog(cfg) => self.set_log(cfg),
                    Command::SetPeriodic(cfg) => self.set_periodic(cfg),
                    Command::RunScript(steps) => {
                        if steps.is_empty() {
                            self.stop_script();
                        } else {
                            self.script = Some(Script {
                                steps: steps.into_iter(),
                                wait: None,
                            });
                            self.script_running(true);
                        }
                    }
                    Command::StopScript => self.stop_script(),
                    Command::RunWorkflow { steps, firmware } => {
                        self.start_workflow(steps, firmware);
                    }
                    Command::StopWorkflow => {
                        self.flags.cancel.store(true, Ordering::Relaxed);
                        self.stop_workflow();
                    }
                    Command::StartTransfer { path, block_size } => {
                        let started = Instant::now();
                        let _ = self.transfer(t, &path, block_size)?;
                        self.restart_periodic_timer();
                        if let Some((clock, _)) = self.script.as_mut().and_then(|s| s.wait.as_mut())
                        {
                            *clock += started.elapsed();
                        }
                    }
                    Command::CancelTransfer => self.flags.cancel.store(true, Ordering::Relaxed),
                }
            }
            if self.flags.close.load(Ordering::Relaxed) {
                break;
            }
            // Do not send scheduled data ahead of queued controls (e.g. StopScript).
            if self.deferred.is_empty() {
                self.scheduled(t)?;
            }
            let n = t.read(&mut buf)?;
            let now = Local::now();
            if n != 0 {
                self.with_log(|log| log.feed(Dir::Rx, &buf[..n], now));
                self.feed_workflow_rx(&buf[..n]);
                self.events.receive(&buf[..n], now);
            } else if self.log.is_some() {
                self.with_log(|log| log.tick(now));
            }
        }
        Ok(())
    }
    fn transfer(
        &mut self,
        t: &mut dyn Transport,
        path: &Path,
        block_size: BlockSize,
    ) -> io::Result<bool> {
        let id = self.events.id;
        let mut disconnect = None;
        self.with_log(|log| log.event(&format!("开始传输：{}", path.display()), Local::now()));
        self.events.emit(SessionEvent::TransferStep {
            id,
            msg: format!("正在读取固件：{}", path.display()),
            ts: Local::now(),
        });
        let result = fs::read(path)
            .map_err(|e| format!("无法读取固件：{e}"))
            .and_then(|data| {
                let next_is_injection = AtomicBool::new(false);
                let events = &self.events;
                let mut t = TransferIo {
                    inner: t,
                    next_is_injection: &next_is_injection,
                    log: &mut self.log,
                    events,
                };
                let total = data.len();
                events.emit(SessionEvent::TransferStep {
                    id,
                    msg: format!("已读取固件 {total} 字节"),
                    ts: Local::now(),
                });
                events.emit(SessionEvent::Transfer {
                    id,
                    progress: crate::protocol::Progress { sent: 0, total },
                });
                Xmodem1k::new(block_size)
                    .send(
                        &mut t,
                        &data,
                        &self.flags.cancel,
                        &mut |progress| events.emit(SessionEvent::Transfer { id, progress }),
                        &mut || {
                            if self.flags.close.load(Ordering::Relaxed)
                                || self.flags.cancel.load(Ordering::Relaxed)
                            {
                                return None;
                            }
                            while let Ok(command) = self.commands.try_recv() {
                                match command {
                                    Command::Send(data) => {
                                        next_is_injection.store(true, Ordering::Relaxed);
                                        return Some(data);
                                    }
                                    other => self.deferred.push_back(other),
                                }
                            }
                            None
                        },
                        &mut |msg| {
                            events.emit(SessionEvent::TransferStep {
                                id,
                                msg,
                                ts: Local::now(),
                            })
                        },
                    )
                    .map_err(|e| match e {
                        XferError::Io(err) if is_disconnect(&err) => {
                            let msg = format!("串口断开，Xmodem 传输已中止：{err}");
                            disconnect = Some(err);
                            msg
                        }
                        other => other.to_string(),
                    })
            });
        self.with_log(|log| {
            let msg = match &result {
                Ok(()) => "结束传输：成功".into(),
                Err(e) => format!("结束传输：{e}"),
            };
            log.event(&msg, Local::now())
        });
        let ok = result.is_ok();
        self.events.emit(match result {
            Ok(()) => SessionEvent::TransferDone { id },
            Err(msg) => SessionEvent::TransferFailed { id, msg },
        });
        match disconnect {
            Some(err) => Err(err),
            None => Ok(ok),
        }
    }
}

enum ExpectPoll {
    Waiting,
    Matched,
    Failed(String),
}

fn transmit(log: &mut Option<LogSink>, events: &Emitter, data: Vec<u8>, during_transfer: bool) {
    let ts = Local::now();
    with_log(log, events, |log| {
        log.feed(
            if during_transfer {
                Dir::TransferTx
            } else {
                Dir::Tx
            },
            &data,
            ts,
        )
    });
    events.emit(SessionEvent::Tx {
        id: events.id,
        data,
        ts,
        during_transfer,
    });
}

struct TransferIo<'a> {
    inner: &'a mut dyn Transport,
    next_is_injection: &'a AtomicBool,
    log: &'a mut Option<LogSink>,
    events: &'a Emitter,
}
impl Transport for TransferIo<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let result = self.inner.read(buf);
        if self.log.is_some() {
            with_log(self.log, self.events, |log| log.tick(Local::now()));
        }
        result
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        let injected = self.next_is_injection.swap(false, Ordering::Relaxed);
        self.inner.write_all(data)?;
        if injected {
            transmit(self.log, self.events, data.to_vec(), true);
        }
        Ok(())
    }
    fn set_timeout(&mut self, t: Duration) -> io::Result<()> {
        self.inner.set_timeout(t)
    }
}
