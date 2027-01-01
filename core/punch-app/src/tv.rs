//! TVs with Google Cast: those in this network, and those near paired devices.

use crate::{App, Result};
use punch_core::devices::tv::{Near, TvHelper, TvRequest};
use punch_tv::Tv;
use std::time::Duration;

const LOOK: Duration = Duration::from_secs(3);

/// The TVs in this network. Takes some seconds.
pub async fn tvs_here() -> Vec<Tv> {
    let mut all = punch_tv::find(LOOK).await;
    all.extend(pretended());
    all
}

/// A TV for tests, which can be anywhere. Never in a release.
fn pretended() -> Option<Tv> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let address = std::env::var("PUNCH_TEST_TV").ok()?.parse().ok()?;
    Some(Tv {
        id: "test".into(),
        name: "Test TV".into(),
        model: "Pretended".into(),
        address,
    })
}

impl App {
    /// Ask a paired device for help with the TVs near it.
    pub async fn tv_helper(&self, device: &str) -> Result<TvHelper> {
        let device = self.device(device).await?.id;
        // A relay is too slow for pictures, and not meant for them.
        let context = self.context().with_direct_only(true);
        let caller = self.caller(context).await?;
        // On a task of its own: calling needs more stack than a page's command.
        let calling = tokio::spawn(async move { caller.tv_helper(&device).await });
        Ok(calling.await.map_err(anyhow::Error::from)??)
    }

    /// It only has the permission for that, so nobody is asked.
    pub(crate) async fn help_with_tv(&self, request: TvRequest) {
        let find = || async {
            let tvs = if self.0.options.television {
                // Whoever allowed it meant this one, and not all in the house.
                let here = self.this_device().await;
                let name = here.map(|it| it.name).unwrap_or_default();
                punch_tv::find_own(LOOK, &name).await
            } else {
                tvs_here().await
            };
            let near = |it: Tv| Near {
                id: it.id,
                name: it.name,
                model: it.model,
                address: it.address,
            };
            tvs.into_iter().map(near).collect()
        };
        if let Err(error) = request.help(&self.context(), find).await {
            tracing::debug!("helping with a TV ended: {error:#}");
        }
    }
}
