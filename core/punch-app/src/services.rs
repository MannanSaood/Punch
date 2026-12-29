//! Programs on this computer that wait for connections. Listing them shares
//! nothing.

use crate::model::Service;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use punch_core::ForwardProtocol;

/// What usually runs on a port. Only a hint for the person who chooses.
const KNOWN: [(u16, &str); 24] = [
    (22, "SSH"),
    (80, "Web server"),
    (443, "Web server"),
    (631, "Printing"),
    (1883, "MQTT"),
    (3000, "Development server"),
    (3306, "MySQL"),
    (3389, "Remote Desktop"),
    (4200, "Angular"),
    (5000, "Development server"),
    (5173, "Vite"),
    (5432, "PostgreSQL"),
    (5900, "VNC"),
    (6379, "Redis"),
    (7777, "Punch dashboard"),
    (8000, "Development server"),
    (8080, "Web server"),
    (8096, "Jellyfin"),
    (8123, "Home Assistant"),
    (8888, "Jupyter"),
    (9000, "Portainer"),
    (11434, "Ollama"),
    (27017, "MongoDB"),
    (32400, "Plex"),
];

pub(crate) fn name_of(port: u16) -> &'static str {
    let known = KNOWN.iter().find(|(known, _)| *known == port);
    known.map_or("", |(_, name)| name)
}

/// May take a second. Empty where the system does not tell, such as on Android.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
pub(crate) fn running() -> Vec<Service> {
    use listeners::Protocol;
    use std::collections::BTreeMap;
    let mut found = BTreeMap::new();
    let all = listeners::get_all().unwrap_or_default();
    for it in all.into_iter().filter(|it| it.protocol == Protocol::TCP) {
        let port = it.socket.port();
        found.entry(port).or_insert_with(|| Service {
            port,
            protocol: ForwardProtocol::Tcp,
            name: name_of(port).to_string(),
            program: it.process.name,
        });
    }
    // Windows and macOS keep many of their own open, which nobody wants here.
    let own = [
        "svchost.exe",
        "lsass.exe",
        "wininit.exe",
        "services.exe",
        "spoolsv.exe",
        "System",
        "rapportd",
        "ControlCenter",
        "launchd",
        "systemd-resolved",
        "systemd-resolve",
    ];
    found.retain(|_, it| !own.contains(&it.program.as_str()) && it.port != 0);
    found.into_values().collect()
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(crate) fn running() -> Vec<Service> {
    vec![]
}
