use super::private_fs;
use crate::token::{Token, TokenType};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// A persisted token entry in ~/.punch/tokens.json
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct StoredToken {
    pub code: String,
    pub token_type: StoredTokenType,
    pub created_at: DateTime<Utc>,
    pub last_used: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "type")]
#[allow(clippy::enum_variant_names)]
pub enum StoredTokenType {
    TNo,
    QNo { remaining: u32 },
    PNo { verified: bool },
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TokenUseResult {
    Ephemeral,
    Quantised { remaining: u32 },
    Permanent,
}

impl StoredToken {
    /// Returns true if this token can still be used.
    pub fn is_valid(&self) -> bool {
        match &self.token_type {
            StoredTokenType::TNo => true, // checked once then removed
            StoredTokenType::QNo { remaining } => *remaining > 0,
            StoredTokenType::PNo { verified } => *verified,
        }
    }

    /// Human readable status for display.
    pub fn status(&self) -> String {
        match &self.token_type {
            StoredTokenType::TNo => "Temporary (single use)".to_string(),
            StoredTokenType::QNo { remaining } => {
                format!("Quantised ({} uses remaining)", remaining)
            }
            StoredTokenType::PNo { verified } => {
                if *verified {
                    "Permanent (verified)".to_string()
                } else {
                    "Permanent (not verified)".to_string()
                }
            }
        }
    }
}

struct TokenStore {
    path: PathBuf,
    ephemeral: Mutex<HashSet<String>>,
}

impl TokenStore {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            ephemeral: Mutex::new(HashSet::new()),
        }
    }

    async fn lock(&self) -> anyhow::Result<std::fs::File> {
        private_fs::ensure_directory(self.path.parent().unwrap())?;
        private_fs::lock(&self.path.with_extension("lock")).await
    }

    async fn load(&self) -> anyhow::Result<Vec<StoredToken>> {
        let content = match private_fs::read(&self.path, 1024 * 1024).await {
            Ok(content) => content,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(vec![])
            }
            Err(error) => return Err(error),
        };
        let tokens: Vec<StoredToken> = serde_json::from_slice(&content)?;
        let mut codes = HashSet::new();
        anyhow::ensure!(
            tokens.iter().all(|token| codes.insert(&token.code)),
            "duplicate stored token codes"
        );
        Ok(tokens)
    }

    async fn save(&self, tokens: &[StoredToken]) -> anyhow::Result<()> {
        private_fs::replace(&self.path, &serde_json::to_vec_pretty(tokens)?).await
    }

    async fn store(&self, token: &Token) -> anyhow::Result<()> {
        anyhow::ensure!(token.can_connect(), "token must have at least one use");
        let _lock = self.lock().await?;
        let mut tokens = self.load().await?;
        anyhow::ensure!(
            !tokens.iter().any(|t| t.code == token.code)
                && !self.ephemeral.lock().unwrap().contains(&token.code),
            "token code collision; generate a new token"
        );
        if token.token_type == TokenType::TNo {
            self.ephemeral.lock().unwrap().insert(token.code.clone());
            return Ok(());
        }
        tokens.push(StoredToken {
            code: token.code.clone(),
            token_type: match token.token_type {
                TokenType::TNo => unreachable!(),
                TokenType::QNo { remaining } => StoredTokenType::QNo { remaining },
                TokenType::PNo => StoredTokenType::PNo { verified: false },
            },
            created_at: Utc::now(),
            last_used: None,
        });
        self.save(&tokens).await
    }

    async fn consume(&self, code: &str) -> anyhow::Result<TokenUseResult> {
        // The operating-system lock spans read, validation, decrement and atomic
        // replacement, including independent CLI/sidecar processes.
        let _lock = self.lock().await?;
        let mut tokens = self.load().await?;
        let Some(index) = tokens.iter().position(|token| token.code == code) else {
            anyhow::ensure!(
                self.ephemeral.lock().unwrap().remove(code),
                "unknown, exhausted or revoked token"
            );
            return Ok(TokenUseResult::Ephemeral);
        };
        anyhow::ensure!(
            tokens[index].is_valid(),
            "token is exhausted or requires verification"
        );
        let result = match tokens[index].token_type {
            StoredTokenType::TNo => {
                tokens.remove(index);
                TokenUseResult::Ephemeral
            }
            StoredTokenType::QNo { remaining } => {
                if remaining == 1 {
                    tokens.remove(index);
                } else {
                    tokens[index].token_type = StoredTokenType::QNo {
                        remaining: remaining - 1,
                    };
                    tokens[index].last_used = Some(Utc::now());
                }
                TokenUseResult::Quantised {
                    remaining: remaining - 1,
                }
            }
            StoredTokenType::PNo { verified: true } => {
                tokens[index].last_used = Some(Utc::now());
                TokenUseResult::Permanent
            }
            StoredTokenType::PNo { verified: false } => unreachable!(),
        };
        self.save(&tokens).await?;
        Ok(result)
    }

    async fn verify(&self, code: &str) -> anyhow::Result<()> {
        let _lock = self.lock().await?;
        let mut tokens = self.load().await?;
        let token = tokens
            .iter_mut()
            .find(|t| t.code == code)
            .ok_or_else(|| anyhow::anyhow!("token not found"))?;
        anyhow::ensure!(
            matches!(token.token_type, StoredTokenType::PNo { .. }),
            "token is not a P-No token"
        );
        token.token_type = StoredTokenType::PNo { verified: true };
        self.save(&tokens).await
    }

    async fn revoke(&self, code: &str) -> anyhow::Result<()> {
        let _lock = self.lock().await?;
        let mut tokens = self.load().await?;
        let before = tokens.len();
        tokens.retain(|t| t.code != code);
        let ephemeral = self.ephemeral.lock().unwrap().remove(code);
        anyhow::ensure!(tokens.len() != before || ephemeral, "token not found");
        self.save(&tokens).await
    }
}

fn store() -> anyhow::Result<&'static TokenStore> {
    static STORE: OnceLock<TokenStore> = OnceLock::new();
    let directory = private_fs::state_directory(false)?;
    Ok(STORE.get_or_init(|| TokenStore::new(directory.join("tokens.json"))))
}

/// Display-only compatibility API. Authorization uses the fallible loader.
pub async fn load_tokens() -> Vec<StoredToken> {
    let result = async {
        let store = store()?;
        let _lock = store.lock().await?;
        store.load().await
    }
    .await;
    result.unwrap_or_default()
}

/// Register T-No in memory only; persist Q-No/P-No without overwriting collisions.
pub async fn store_token(token: &Token) -> anyhow::Result<()> {
    store()?.store(token).await
}
pub async fn check_and_consume(code: &str) -> anyhow::Result<TokenUseResult> {
    store()?.consume(code).await
}
pub async fn verify_pno_token(code: &str) -> anyhow::Result<()> {
    store()?.verify(code).await
}
pub async fn list_tokens() -> Vec<StoredToken> {
    load_tokens().await
}
pub async fn revoke_token(code: &str) -> anyhow::Result<()> {
    store()?.revoke(code).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_consumer_process() {
        let Some(path) = std::env::var_os("PUNCH_TEST_TOKEN_STORE") else {
            return;
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let store = TokenStore::new(PathBuf::from(path));
        assert!(runtime.block_on(store.consume("4829")).is_ok());
    }

    #[tokio::test]
    async fn separate_processes_cannot_exceed_a_quantised_budget() {
        let store = test_store();
        store
            .store(&Token {
                code: "4829".into(),
                token_type: TokenType::QNo { remaining: 3 },
            })
            .await
            .unwrap();
        let executable = std::env::current_exe().unwrap();
        let mut children = Vec::new();
        for _ in 0..8 {
            children.push(
                std::process::Command::new(&executable)
                    .args([
                        "--exact",
                        "internal::token_store::tests::token_consumer_process",
                    ])
                    .env("PUNCH_TEST_TOKEN_STORE", &store.path)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .unwrap(),
            );
        }
        let mut successes = 0;
        for child in &mut children {
            successes += usize::from(child.wait().unwrap().success());
        }
        assert_eq!(successes, 3);
        assert!(store.consume("4829").await.is_err());
        tokio::fs::remove_dir_all(store.path.parent().unwrap())
            .await
            .unwrap();
    }

    fn test_store() -> TokenStore {
        let directory = std::env::temp_dir().join(format!("punch-tokens-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        TokenStore::new(directory.join("tokens.json"))
    }

    #[tokio::test]
    async fn rejects_unknown_exhausted_revoked_and_corrupt_state() {
        let store = test_store();
        assert!(store.consume("4829").await.is_err());
        let token = Token {
            code: "4829".into(),
            token_type: TokenType::QNo { remaining: 1 },
        };
        store.store(&token).await.unwrap();
        store.consume(&token.code).await.unwrap();
        assert!(store.consume(&token.code).await.is_err());
        store.store(&token).await.unwrap();
        store.revoke(&token.code).await.unwrap();
        assert!(store.consume(&token.code).await.is_err());
        tokio::fs::write(&store.path, b"broken json").await.unwrap();
        assert!(store.consume(&token.code).await.is_err());
        assert!(store.store(&token).await.is_err());
        tokio::fs::remove_dir_all(store.path.parent().unwrap())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn ephemeral_tokens_are_registered_consumed_once_and_never_persisted() {
        let store = test_store();
        let token = Token {
            code: "5931".into(),
            token_type: TokenType::TNo,
        };
        store.store(&token).await.unwrap();
        assert!(!store.path.exists());
        assert!(store.store(&token).await.is_err());
        assert!(store.consume(&token.code).await.is_ok());
        assert!(store.consume(&token.code).await.is_err());
        tokio::fs::remove_dir_all(store.path.parent().unwrap())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn independent_stores_serialize_exact_use_count() {
        let store = test_store();
        store
            .store(&Token {
                code: "4829".into(),
                token_type: TokenType::QNo { remaining: 3 },
            })
            .await
            .unwrap();
        let mut tasks = Vec::new();
        for _ in 0..16 {
            let contender = TokenStore::new(store.path.clone());
            tasks.push(tokio::spawn(async move {
                contender.consume("4829").await.is_ok()
            }));
        }
        let mut successes = 0;
        for task in tasks {
            successes += usize::from(task.await.unwrap());
        }
        assert_eq!(successes, 3);
        assert!(store.consume("4829").await.is_err());
        tokio::fs::remove_dir_all(store.path.parent().unwrap())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn permanent_tokens_require_verification_and_remain_revocable() {
        let store = test_store();
        let token = Token {
            code: "4829".into(),
            token_type: TokenType::PNo,
        };
        store.store(&token).await.unwrap();
        assert!(store.consume(&token.code).await.is_err());
        store.verify(&token.code).await.unwrap();
        assert_eq!(
            store.consume(&token.code).await.unwrap(),
            TokenUseResult::Permanent
        );
        assert_eq!(
            store.consume(&token.code).await.unwrap(),
            TokenUseResult::Permanent
        );
        store.revoke(&token.code).await.unwrap();
        assert!(store.consume(&token.code).await.is_err());
        tokio::fs::remove_dir_all(store.path.parent().unwrap())
            .await
            .unwrap();
    }
}
