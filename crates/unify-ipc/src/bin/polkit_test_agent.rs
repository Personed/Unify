use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use zbus::{interface, DBusError};
use zvariant::{OwnedValue, Value};

fn process_start_time(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let after_comm = stat.rsplit_once(") ").unwrap().1;
    after_comm
        .split_ascii_whitespace()
        .nth(19)
        .unwrap()
        .parse()
        .unwrap()
}

struct Agent {
    uid: u32,
    authentications: AtomicUsize,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum AgentError {
    Cancelled,
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
}

#[interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    #[allow(clippy::too_many_arguments)]
    async fn begin_authentication(
        &self,
        _action_id: String,
        _message: String,
        _icon_name: String,
        _details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedValue>)>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> Result<(), AgentError> {
        let authentication = self.authentications.fetch_add(1, Ordering::SeqCst) + 1;
        if authentication > 1 {
            println!("cancelando {cookie}");
            return Err(AgentError::Cancelled);
        }
        let Some(identity) = identities.into_iter().next() else {
            return Err(AgentError::Failed("sem identidade".into()));
        };
        let proxy = zbus::Proxy::new(
            connection,
            "org.freedesktop.PolicyKit1",
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
        )
        .await
        .map_err(AgentError::ZBus)?;
        match proxy
            .call_method(
                "AuthenticationAgentResponse2",
                &(self.uid, cookie, identity),
            )
            .await
        {
            Ok(_) => println!("response accepted"),
            Err(error) => println!("response error {error}"),
        }
        println!("approved");
        Ok(())
    }

    async fn cancel_authentication(&self, cookie: String) {
        println!("cancelled {cookie}");
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let output = std::process::Command::new("id").arg("-u").output()?;
    let uid: u32 = String::from_utf8_lossy(&output.stdout).trim().parse()?;
    let connection = zbus::Connection::system().await?;
    let path = "/dev/unify/TestAgent";
    connection
        .object_server()
        .at(
            path,
            Agent {
                uid,
                authentications: AtomicUsize::new(0),
            },
        )
        .await?;
    let unique = connection.unique_name().unwrap().as_str().to_string();
    let mut details = HashMap::new();
    let registered_pid = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(std::process::id);
    details.insert("pid", Value::from(registered_pid));
    details.insert(
        "start-time",
        Value::from(process_start_time(registered_pid)),
    );
    let subject = ("unix-process", details);
    let proxy = zbus::Proxy::new(
        &connection,
        "org.freedesktop.PolicyKit1",
        "/org/freedesktop/PolicyKit1/Authority",
        "org.freedesktop.PolicyKit1.Authority",
    )
    .await?;
    proxy
        .call_method("RegisterAuthenticationAgent", &(subject, "C", path))
        .await?;
    println!("registered {unique}");
    use std::io::Write;
    std::io::stdout().flush()?;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
    }
}
