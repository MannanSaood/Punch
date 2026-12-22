use std::net::SocketAddr;
use tokio::net::UdpSocket;
use tokio::time::{timeout, Duration};

const STUN_SERVERS: &[&str] = &[
    "stun.l.google.com:19302",
    "stun1.l.google.com:19302",
    "stun.cloudflare.com:3478",
];

pub struct StunClient;
impl Default for StunClient {
    fn default() -> Self {
        Self::new()
    }
}
impl StunClient {
    pub fn new() -> Self {
        StunClient
    }

    /// Try each STUN server until one works.
    /// Returns None if all fail — caller falls back to relay.
    pub async fn discover(&self) -> Option<SocketAddr> {
        for server in STUN_SERVERS {
            match self.query(server).await {
                Ok(addr) => {
                    tracing::debug!("STUN via {}: {}", server, addr);
                    return Some(addr);
                }
                Err(e) => {
                    tracing::debug!("STUN {} failed: {}", server, e);
                }
            }
        }
        None
    }

    async fn query(&self, server: &str) -> anyhow::Result<SocketAddr> {
        let socket = UdpSocket::bind("0.0.0.0:0").await?;

        let server_addr: SocketAddr = tokio::net::lookup_host(server)
            .await?
            .next()
            .ok_or_else(|| anyhow::anyhow!("DNS failed for {}", server))?;

        // STUN Binding Request — 20 byte header, RFC 5389
        let mut req = [0u8; 20];
        req[0] = 0x00;
        req[1] = 0x01; // Binding Request
        req[2] = 0x00;
        req[3] = 0x00; // Length: 0 attributes
        req[4] = 0x21;
        req[5] = 0x12;
        req[6] = 0xA4;
        req[7] = 0x42; // Magic cookie
        for b in &mut req[8..20] {
            *b = rand::random();
        } // Transaction ID

        socket.connect(server_addr).await?;
        socket.send(&req).await?;

        let mut buf = [0u8; 512];
        let n = timeout(Duration::from_secs(3), socket.recv(&mut buf)).await??;
        anyhow::ensure!(
            n >= 20 && buf[8..20] == req[8..20],
            "STUN transaction mismatch"
        );

        self.parse_response(&buf[..n], &req[4..8])
    }

    fn parse_response(&self, data: &[u8], magic: &[u8]) -> anyhow::Result<SocketAddr> {
        if data.len() < 20 {
            anyhow::bail!("Response too short");
        }
        // Must be a Binding Response (0x0101)
        if data[0] != 0x01 || data[1] != 0x01 {
            anyhow::bail!("Not a binding response");
        }

        let msg_len = u16::from_be_bytes([data[2], data[3]]) as usize;
        anyhow::ensure!(
            magic.len() == 4 && data[4..8] == *magic,
            "invalid STUN cookie"
        );
        anyhow::ensure!(
            msg_len.is_multiple_of(4) && msg_len <= data.len() - 20,
            "truncated STUN attributes"
        );
        let data = &data[..20 + msg_len];
        let mut offset = 20;

        while offset + 4 <= 20 + msg_len {
            let attr_type = u16::from_be_bytes([data[offset], data[offset + 1]]);
            let attr_len = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
            offset += 4;

            if offset + attr_len > data.len() {
                break;
            }

            match attr_type {
                // XOR-MAPPED-ADDRESS (preferred)
                0x0020 if attr_len == 8 && data[offset + 1] == 1 => {
                    let xport = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) ^ 0x2112;
                    let ip = [
                        data[offset + 4] ^ magic[0],
                        data[offset + 5] ^ magic[1],
                        data[offset + 6] ^ magic[2],
                        data[offset + 7] ^ magic[3],
                    ];
                    return Ok(SocketAddr::from((ip, xport)));
                }
                // MAPPED-ADDRESS (fallback)
                0x0001 if attr_len == 8 && data[offset + 1] == 1 => {
                    let port = u16::from_be_bytes([data[offset + 2], data[offset + 3]]);
                    let ip = [
                        data[offset + 4],
                        data[offset + 5],
                        data[offset + 6],
                        data[offset + 7],
                    ];
                    return Ok(SocketAddr::from((ip, port)));
                }
                _ => {}
            }
            offset += (attr_len + 3) & !3; // pad to 4-byte boundary
        }

        anyhow::bail!("No mapped address in response")
    }
}

#[cfg(test)]
mod tests {
    use super::StunClient;
    use std::net::{Ipv4Addr, SocketAddr};

    const MAGIC: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];

    #[test]
    fn parses_xor_mapped_ipv4_address() {
        let ip = Ipv4Addr::new(203, 0, 113, 7).octets();
        let port = 51820u16;
        let mut response = vec![0u8; 32];
        response[0..2].copy_from_slice(&0x0101u16.to_be_bytes());
        response[2..4].copy_from_slice(&12u16.to_be_bytes());
        response[4..8].copy_from_slice(&MAGIC);
        response[20..22].copy_from_slice(&0x0020u16.to_be_bytes());
        response[22..24].copy_from_slice(&8u16.to_be_bytes());
        response[25] = 0x01;
        response[26..28].copy_from_slice(&(port ^ 0x2112).to_be_bytes());
        for index in 0..4 {
            response[28 + index] = ip[index] ^ MAGIC[index];
        }

        let parsed = StunClient::new().parse_response(&response, &MAGIC).unwrap();
        assert_eq!(parsed, SocketAddr::from((ip, port)));
    }

    #[test]
    fn parses_plain_mapped_ipv4_address() {
        let ip = Ipv4Addr::new(192, 0, 2, 42).octets();
        let port = 3478u16;
        let mut response = vec![0u8; 32];
        response[0..2].copy_from_slice(&0x0101u16.to_be_bytes());
        response[2..4].copy_from_slice(&12u16.to_be_bytes());
        response[4..8].copy_from_slice(&MAGIC);
        response[20..22].copy_from_slice(&0x0001u16.to_be_bytes());
        response[22..24].copy_from_slice(&8u16.to_be_bytes());
        response[25] = 0x01;
        response[26..28].copy_from_slice(&port.to_be_bytes());
        response[28..32].copy_from_slice(&ip);

        let parsed = StunClient::new().parse_response(&response, &MAGIC).unwrap();
        assert_eq!(parsed, SocketAddr::from((ip, port)));
    }

    #[test]
    fn rejects_invalid_or_unmapped_responses() {
        let client = StunClient::new();
        assert!(client.parse_response(&[0; 19], &MAGIC).is_err());

        let mut wrong_type = vec![0u8; 20];
        wrong_type[0..2].copy_from_slice(&0x0111u16.to_be_bytes());
        assert!(client.parse_response(&wrong_type, &MAGIC).is_err());

        let mut no_mapping = vec![0u8; 24];
        no_mapping[0..2].copy_from_slice(&0x0101u16.to_be_bytes());
        no_mapping[2..4].copy_from_slice(&4u16.to_be_bytes());
        assert!(client.parse_response(&no_mapping, &MAGIC).is_err());
    }

    #[test]
    fn malformed_length_corpus_never_panics() {
        let client = StunClient::new();
        for size in 0..128 {
            for declared in [0u16, 4, 8, 12, 128, u16::MAX] {
                let mut packet = vec![0u8; size];
                if size >= 20 {
                    packet[..2].copy_from_slice(&0x0101u16.to_be_bytes());
                    packet[2..4].copy_from_slice(&declared.to_be_bytes());
                    packet[4..8].copy_from_slice(&MAGIC);
                }
                let _ = client.parse_response(&packet, &MAGIC);
            }
        }
        let mut packet = vec![0u8; 20];
        packet[..2].copy_from_slice(&0x0101u16.to_be_bytes());
        packet[2..4].copy_from_slice(&4u16.to_be_bytes());
        packet[4..8].copy_from_slice(&MAGIC);
        assert!(client.parse_response(&packet, &MAGIC).is_err());
    }
}
