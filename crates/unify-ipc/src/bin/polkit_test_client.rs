#[tokio::main]
async fn main() -> zbus::Result<()> {
    let connection = zbus::Connection::system().await?;
    println!("{}", connection.unique_name().unwrap().as_str());
    use std::io::Write;
    std::io::stdout().flush().unwrap();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
    }
}
