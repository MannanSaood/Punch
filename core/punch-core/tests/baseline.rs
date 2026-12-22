use punch_core::{
    safety::{classify, RiskLevel},
    token::Token,
    transfer::chunk_size_for,
    ForwardHandshake, ForwardProtocol, PipeHandshake, ShellHandshake, TokenType, TransferMeta,
};
use serde_json::json;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

#[test]
fn generated_tokens_have_valid_codes_and_requested_types() {
    let cases = [
        (Token::generate(None, false), TokenType::TNo),
        (
            Token::generate(Some(7), false),
            TokenType::QNo { remaining: 7 },
        ),
        (Token::generate(None, true), TokenType::PNo),
    ];

    for (token, expected_type) in cases {
        assert_eq!(token.code.len(), 4);
        assert!(token.code.bytes().all(|byte| byte.is_ascii_digit()));
        assert!((1000..9999).contains(&token.code.parse::<u16>().unwrap()));
        assert_eq!(token.token_type, expected_type);
    }
}

#[test]
fn token_labels_are_stable() {
    let cases = [
        (TokenType::TNo, "T-No", "T-No"),
        (
            TokenType::QNo { remaining: 3 },
            "Q-No",
            "Q-No (3x remaining)",
        ),
        (TokenType::PNo, "P-No", "P-No"),
    ];

    for (token_type, label, display) in cases {
        let token = Token {
            code: "4829".to_string(),
            token_type,
        };
        assert_eq!(token.display_label(), label);
        assert_eq!(token.token_type.to_string(), display);
    }
}

#[test]
fn transfer_chunk_size_changes_at_documented_boundaries() {
    let cases = [
        (0, MB),
        (100 * MB, MB),
        (100 * MB + 1, 4 * MB),
        (GB, 4 * MB),
        (GB + 1, 16 * MB),
        (10 * GB, 16 * MB),
        (10 * GB + 1, 64 * MB),
    ];

    for (file_size, expected_chunk_size) in cases {
        assert_eq!(chunk_size_for(file_size), expected_chunk_size);
    }
}

#[test]
fn file_risk_classification_handles_known_and_unknown_extensions() {
    let cases = [
        ("installer.EXE", RiskLevel::High),
        ("script.ps1", RiskLevel::High),
        ("bundle.tar", RiskLevel::Medium),
        ("archive.ZIP", RiskLevel::Medium),
        ("report.pdf", RiskLevel::Low),
        ("README", RiskLevel::Low),
    ];

    for (filename, expected_risk) in cases {
        assert_eq!(classify(filename), expected_risk);
    }
}

#[test]
fn public_data_structures_have_stable_json_shapes() {
    let token = Token {
        code: "4829".to_string(),
        token_type: TokenType::QNo { remaining: 3 },
    };
    assert_eq!(
        serde_json::to_value(&token).unwrap(),
        json!({"code": "4829", "token_type": {"QNo": {"remaining": 3}}})
    );

    let transfer = TransferMeta {
        filename: "report.pdf".to_string(),
        total_size: 42,
        chunk_count: 1,
        chunk_size: MB,
        file_checksum: "abc123".to_string(),
        node_addr: "{\"id\":\"node\"}".to_string(),
        parallel_streams: 8,
    };
    let transfer_json = serde_json::to_value(&transfer).unwrap();
    assert_eq!(transfer_json["filename"], "report.pdf");
    assert_eq!(transfer_json["parallel_streams"], 8);
    let decoded_transfer: TransferMeta = serde_json::from_value(transfer_json).unwrap();
    assert_eq!(decoded_transfer.chunk_size, MB);
    assert_eq!(decoded_transfer.file_checksum, "abc123");

    assert_eq!(serde_json::to_value(ForwardProtocol::Tcp).unwrap(), "tcp");
    let forward = ForwardHandshake {
        allowed_port: 8096,
        protocol: ForwardProtocol::Both,
        max_streams: 50,
        session_fingerprint: "3a7f-12bc-88de".to_string(),
        token_type: "T-No".to_string(),
        endpoint_addr: "endpoint".to_string(),
    };
    let forward_json = serde_json::to_value(&forward).unwrap();
    assert_eq!(forward_json["protocol"], "both");
    let decoded_forward: ForwardHandshake = serde_json::from_value(forward_json).unwrap();
    assert_eq!(decoded_forward.allowed_port, 8096);

    let pipe = PipeHandshake {
        endpoint_addr: "pipe-endpoint".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&pipe).unwrap(),
        json!({"endpoint_addr": "pipe-endpoint"})
    );

    let shell = ShellHandshake {
        endpoint_addr: "shell-endpoint".to_string(),
        session_fingerprint: "abcd-ef01-2345".to_string(),
        token_type: "P-No".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&shell).unwrap(),
        json!({
            "endpoint_addr": "shell-endpoint",
            "session_fingerprint": "abcd-ef01-2345",
            "token_type": "P-No"
        })
    );
}
