//! Windows' notifications, read for KipShell's own Notification Center through
//! UserNotificationListener (works unpackaged once the user allows notification access).
//! The texts are only shown in the panel: never logged.

use super::wait_async;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// 100 ns ticks between 1601-01-01 (WinRT DateTime) and 1970-01-01.
const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const WAIT_SECS: u64 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    /// To open the app on a click (`shell:AppsFolder\<aumid>`).
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Unix seconds.
    pub time: i64,
}

pub struct Notices {
    listener: UserNotificationListener,
}

impl Notices {
    /// None when Windows has no listener here or the user denied access.
    pub fn open() -> Option<Notices> {
        let listener = UserNotificationListener::Current().ok()?;
        let mut status = listener.GetAccessStatus().ok()?;
        if status == UserNotificationListenerAccessStatus::Unspecified {
            status = wait_async(listener.RequestAccessAsync().ok()?, 30)?;
        }
        (status == UserNotificationListenerAccessStatus::Allowed).then_some(Notices { listener })
    }

    /// Toasts in the action centre, newest first; None when the read failed.
    pub fn list(&self) -> Option<Vec<Notice>> {
        let list = wait_async(self.listener.GetNotificationsAsync(NotificationKinds::Toast).ok()?, WAIT_SECS)?;
        let mut out: Vec<Notice> = list.into_iter().filter_map(|n| read(&n)).collect();
        out.sort_by(|a, b| b.time.cmp(&a.time));
        Some(out)
    }

    pub fn remove(&self, id: u32) {
        let _ = self.listener.RemoveNotification(id);
    }

    /// One by one: ClearNotifications does nothing for an unpackaged app, while removing each works.
    pub fn clear(&self) {
        let Some(list) = self.listener.GetNotificationsAsync(NotificationKinds::Toast).ok().and_then(|op| wait_async(op, WAIT_SECS)) else { return };
        for n in list {
            if let Ok(id) = n.Id() {
                self.remove(id);
            }
        }
    }
}

fn read(n: &UserNotification) -> Option<Notice> {
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|a| a.DisplayInfo().ok()).and_then(|d| d.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default();
    let aumid = info.as_ref().and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let texts: Vec<String> = n
        .Notification()
        .and_then(|t| t.Visual())
        .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
        .and_then(|b| b.GetTextElements())
        .map(|list| list.into_iter().filter_map(|t| t.Text().ok()).map(|s| s.to_string()).filter(|s| !s.trim().is_empty()).collect())
        .unwrap_or_default();
    let (title, body) = match texts.split_first() {
        Some((t, rest)) => (t.clone(), rest.join("\n")),
        None => return None,
    };
    let time = n.CreationTime().map(|d| (d.UniversalTime - UNIX_EPOCH_TICKS) / 10_000_000).unwrap_or(0);
    Some(Notice { id: n.Id().ok()?, app, aumid, title, body, time })
}
