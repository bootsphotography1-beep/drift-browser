//! One policy for the window's tabs and native popups. Only trusted chrome
//! can change it. The tally never contains request data or goes to disk.
use super::{backdrop_folder, Event, Proxy, Result, Shell, TabId, SETTINGS};
use floe::filter::{site, Filter, Policy};
use serde_json::json;
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(super) struct Shield {
    pub filter: Filter,
    pub policy: RefCell<Policy>,
    pub count: Cell<u64>,
    pub queued: Cell<bool>,
    pub updating: Cell<bool>,
    #[cfg(target_os = "macos")]
    pub rules: RefCell<super::macos::Rules>,
}

impl Shield {
    pub fn load() -> Self {
        let policy = backdrop_folder()
            .map(|dir| Policy::load(&dir.join("shield.json")))
            .unwrap_or_default();
        Self {
            policy: RefCell::new(policy),
            ..Self::default()
        }
    }

    pub fn save(&self, policy: Policy) -> Result<()> {
        policy.save(
            &backdrop_folder()
                .ok_or("No preferences directory")?
                .join("shield.json"),
        )?;
        self.policy.replace(policy);
        Ok(())
    }
}

impl Proxy {
    pub fn blocked(&self) {
        let shield = &self.shield;
        shield.count.set(shield.count.get().saturating_add(1));
        if !shield.queued.replace(true) {
            let _ = self.send_event(Event::Blocked);
        }
    }
}

impl Shell {
    /// Settings has its own tab. Offer the shield for the page it came
    /// from only while that page is still open in this container.
    pub fn shield_target(&self) -> Option<TabId> {
        let ws = self.model.current();
        if self.model.tab(ws.active)?.url == SETTINGS {
            self.settings_source
                .filter(|id| self.pages.contains_key(id) && ws.tabs.iter().any(|t| t.id == *id))
        } else {
            Some(ws.active)
        }
    }

    pub fn shield_state(&self) -> serde_json::Value {
        let target = self.shield_target();
        let host = target
            .and_then(|id| self.model.tab(id))
            .and_then(|t| site(&t.url));
        let shield = &self.proxy.shield;
        let policy = shield.policy.borrow();
        json!({
            "host":host, "target":target,
            "enabled":policy.enabled,
            "paused":host.as_ref().is_some_and(|h|policy.paused.contains(h)),
            "exempt":host.as_ref().is_some_and(|h|shield.filter.exempt(h)),
            "count":shield.count.get(),
            "updating":shield.updating.get()
        })
    }

    pub fn change_shield(&self, next: Policy) -> Result<()> {
        let shield = &self.proxy.shield;
        if shield.updating.get() || next == *shield.policy.borrow() {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            super::macos::change_rules(&self.proxy, next)?;
            self.render()?;
        }
        #[cfg(windows)]
        {
            shield.save(next)?;
            let _ = self.proxy.send_event(Event::ShieldChanged(true));
        }
        Ok(())
    }
}
