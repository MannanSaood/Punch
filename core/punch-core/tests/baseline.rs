use punch_core::{
    safety::{classify, RiskLevel},
    transfer::chunk_size_for,
    ForwardOffer, ForwardProtocol, TransferMeta,
};
use serde_json::json;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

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
        ("notes.txt", RiskLevel::Low),
        // Could be a program on macOS or Linux.
        ("README", RiskLevel::Medium),
    ];

    for (filename, expected_risk) in cases {
        assert_eq!(classify(filename), expected_risk);
    }
}

#[test]
fn public_data_structures_have_stable_json_shapes() {
    let transfer = TransferMeta {
        filename: "report.pdf".to_string(),
        total_size: 42,
        chunk_count: 1,
        chunk_size: MB,
        file_checksum: "abc123".to_string(),
        folder: None,
        parallel_streams: 8,
    };
    let transfer_json = serde_json::to_value(&transfer).unwrap();
    assert_eq!(transfer_json["filename"], "report.pdf");
    assert_eq!(transfer_json["parallel_streams"], 8);
    let decoded_transfer: TransferMeta = serde_json::from_value(transfer_json).unwrap();
    assert_eq!(decoded_transfer.chunk_size, MB);
    assert_eq!(decoded_transfer.file_checksum, "abc123");

    assert_eq!(serde_json::to_value(ForwardProtocol::Tcp).unwrap(), "tcp");
    let offer = ForwardOffer {
        port: 8096,
        protocol: ForwardProtocol::Both,
        reusable: true,
    };
    assert_eq!(
        serde_json::to_value(offer).unwrap(),
        json!({"port": 8096, "protocol": "both", "reusable": true})
    );
}
