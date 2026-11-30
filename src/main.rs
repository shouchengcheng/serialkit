fn main() {
    println!("serialkit v{}", env!("CARGO_PKG_VERSION"));
    match serialport::available_ports() {
        Ok(ports) if !ports.is_empty() => {
            for p in ports {
                println!("  {}", p.port_name);
            }
        }
        Ok(_) => println!("  (未发现串口)"),
        Err(e) => eprintln!("枚举串口失败: {e}"),
    }
}
