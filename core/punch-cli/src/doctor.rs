//! `punch doctor`: this network and the past sessions, in plain words.

use punch_core::doctor::{diagnose, Diagnosis, Nat, Outlook, PortMapping};
use punch_core::path::{history, PathRecord, Reach, RelayReason};
use punch_core::ConnectionKind;

/// Older sessions say little about the network of today.
const RECENT: usize = 20;

pub async fn run() -> anyhow::Result<()> {
    println!("Checking this network. This can take 15 seconds.\n");
    let diagnosis = diagnose().await?;
    print!("{}", describe(&diagnosis));
    let sessions = history().await?;
    let recent = &sessions[sessions.len().saturating_sub(RECENT)..];
    print!("{}", summarize(recent));
    Ok(())
}

fn describe(diagnosis: &Diagnosis) -> String {
    let yes = |works| if works { "works" } else { "does not work" };
    let mut lines = vec![];
    if diagnosis.online {
        lines.push(format!("UDP over IPv4:  {}", yes(diagnosis.ipv4)));
        lines.push(format!("UDP over IPv6:  {}", yes(diagnosis.ipv6)));
        lines.push(format!(
            "Router (NAT):   {}",
            match diagnosis.nat {
                Nat::None => "none, this device has a public address",
                Nat::Normal => "normal, which allows hole punching",
                Nat::Hard => "hard, it uses another port for every destination",
                Nat::Unknown => "unknown",
            }
        ));
        lines.push(format!(
            "Port mapping:   {}",
            match diagnosis.port_mapping {
                PortMapping::Works => "works, Punch can ask the router to open a port",
                PortMapping::BehindAnotherRouter =>
                    "opens a port, but there is another router behind this one",
                PortMapping::Refused => "the router offers it but did not open a port",
                PortMapping::Unavailable => "the router does not offer it",
            }
        ));
        lines.push(String::new());
    }
    lines.push(
        match diagnosis.outlook() {
            Outlook::Good => "Direct connections should work with nearly every other network.",
            Outlook::Mixed => {
                "Direct connections should work. If the other device's router is hard, Punch has to guess a port, which takes some seconds and can fail."
            }
            Outlook::Poor if diagnosis.ipv6 => {
                "Direct connections should work when the other device has IPv6 too. Over IPv4 Punch has to guess a port, which takes some seconds and can fail."
            }
            Outlook::Poor => {
                "Punch has to guess a port, which takes some seconds and can fail. If the other device's router is hard too, only a relay is left."
            }
            Outlook::Blocked => "Only devices on the same network can connect directly.",
            Outlook::Unknown => "This check could not find out whether direct connections work.",
        }
        .into(),
    );
    let advice = diagnosis.advice();
    if !advice.is_empty() {
        lines.push("\nWhat to change:".into());
        lines.extend(advice.iter().map(|advice| format!("- {advice}")));
    }
    lines.join("\n") + "\n"
}

fn summarize(sessions: &[PathRecord]) -> String {
    let across: Vec<_> = sessions
        .iter()
        .filter(|session| {
            // A direct path within one network says nothing about hole punching.
            session.last == Some(ConnectionKind::Relay) || session.reach == Some(Reach::Internet)
        })
        .collect();
    if across.is_empty() {
        return "\nNo recent sessions with other networks.\n".into();
    }
    let mut times: Vec<u64> = across
        .iter()
        .filter(|session| session.last == Some(ConnectionKind::Direct))
        .filter_map(|session| session.direct_ms)
        .collect();
    times.sort_unstable();
    let mut text = format!(
        "\nRecent sessions with other networks: {} of {} direct",
        times.len(),
        across.len()
    );
    if let Some(middle) = times.get(times.len() / 2) {
        text += &format!(", typically after {:.1} s", *middle as f64 / 1000.0);
    }
    text += ".\n";
    for (reason, meaning) in [
        (RelayReason::UdpBlocked, "this network blocked UDP"),
        (RelayReason::HardNat, "this device's router is hard"),
        (RelayReason::TooShort, "over before a direct path was found"),
        (
            RelayReason::Unknown,
            "nothing wrong here, so probably the other network",
        ),
    ] {
        let count = across
            .iter()
            .filter(|session| session.relay_reason == Some(reason))
            .count();
        if count > 0 {
            text += &format!("- {count} through a relay: {meaning}\n");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use punch_core::path::IpVersion;

    fn session(last: ConnectionKind, reach: Reach, reason: Option<RelayReason>) -> PathRecord {
        serde_json::from_value(serde_json::json!({
            "ended_at": "2027-01-01T00:00:00Z",
            "purpose": "file",
            "hosting": true,
            "connect_ms": null,
            "first": "relay",
            "last": last,
            "direct_ms": (last == ConnectionKind::Direct).then_some(800),
            "ip": IpVersion::V4,
            "reach": reach,
            "lasted_ms": 5000,
            "relay_reason": reason,
            "network": null,
        }))
        .unwrap()
    }

    #[test]
    fn sessions_within_one_network_do_not_count_as_hole_punching() {
        let direct = |reach| session(ConnectionKind::Direct, reach, None);
        assert_eq!(
            summarize(&[direct(Reach::LocalNetwork), direct(Reach::SharedAddresses)]),
            "\nNo recent sessions with other networks.\n"
        );
        let relayed = session(
            ConnectionKind::Relay,
            Reach::Internet,
            Some(RelayReason::HardNat),
        );
        let text = summarize(&[direct(Reach::ThisDevice), direct(Reach::Internet), relayed]);
        assert!(
            text.contains("1 of 2 direct, typically after 0.8 s."),
            "{text}"
        );
        assert!(
            text.contains("1 through a relay: this device's router is hard"),
            "{text}"
        );
    }

    #[test]
    fn an_offline_device_is_not_told_about_its_router() {
        let text = describe(&Diagnosis {
            online: false,
            ipv4: false,
            ipv6: false,
            nat: Nat::Unknown,
            port_mapping: PortMapping::Unavailable,
            vpn: false,
        });
        assert!(!text.contains("Router"), "{text}");
        assert!(text.contains("No relay answered"), "{text}");
    }
}
