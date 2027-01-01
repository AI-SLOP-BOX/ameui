use crate::notification::ToastTone;

/// A user action produced by an OS/in-app notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationAction {
    /// Re-run the named app action (e.g. a failed upload).
    Retry { action_id: String },
    /// Cancel/dismiss the named app action.
    Cancel { action_id: String },
    /// Navigate to an in-app target.
    Open { target: String },
    /// The notification was dismissed without an explicit choice.
    Dismiss,
    /// Host-defined action name.
    Custom { name: String },
}

impl NotificationAction {
    pub fn retry(action_id: impl Into<String>) -> Self {
        Self::Retry {
            action_id: action_id.into(),
        }
    }

    pub fn cancel(action_id: impl Into<String>) -> Self {
        Self::Cancel {
            action_id: action_id.into(),
        }
    }

    pub fn open(target: impl Into<String>) -> Self {
        Self::Open {
            target: target.into(),
        }
    }

    /// The typed app event this action dispatches. Delegates to `From` so both
    /// spellings can never disagree.
    pub fn to_typed_event(&self) -> TypedEvent {
        TypedEvent::from(self.clone())
    }
}

/// A typed app event: the framework-side representation of a notification
/// action. Distinct actions keep distinct variants and payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedEvent {
    NotificationRetry { action_id: String },
    NotificationCancel { action_id: String },
    NotificationOpened { target: String },
    NotificationDismissed,
    Custom { name: String },
}

impl From<NotificationAction> for TypedEvent {
    fn from(action: NotificationAction) -> Self {
        match action {
            NotificationAction::Retry { action_id } => Self::NotificationRetry { action_id },
            NotificationAction::Cancel { action_id } => Self::NotificationCancel { action_id },
            NotificationAction::Open { target } => Self::NotificationOpened { target },
            NotificationAction::Dismiss => Self::NotificationDismissed,
            NotificationAction::Custom { name } => Self::Custom { name },
        }
    }
}

/// What the app asked the OS to show. Pure data; no OS handle is involved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRequest {
    pub title: String,
    pub body: String,
    pub tone: ToastTone,
    pub action: NotificationAction,
}

impl NotificationRequest {
    pub fn new(
        title: impl Into<String>,
        body: impl Into<String>,
        action: NotificationAction,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            tone: ToastTone::Info,
            action,
        }
    }

    pub fn with_tone(mut self, tone: ToastTone) -> Self {
        self.tone = tone;
        self
    }
}

/// Why a notification had to be delivered in-app. Unsupported environments are
/// mapped to the same safe channel by a host adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    PermissionDenied,
    Unsupported,
}

/// A safe, host-renderable in-app notice (e.g. a `ToastQueue` entry). It keeps
/// the original action so the typed event still flows despite OS denial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InAppNotification {
    pub title: String,
    pub body: String,
    pub tone: ToastTone,
    pub action: NotificationAction,
    pub reason: FallbackReason,
}

impl InAppNotification {
    /// Stable one-line message for an in-app toast/banner renderer.
    pub fn message(&self) -> String {
        if self.body.is_empty() {
            self.title.clone()
        } else {
            format!("{}: {}", self.title, self.body)
        }
    }
}

/// Whether the OS granted notification permission. Hosts map an unsupported
/// platform or a denied prompt to [`NotificationPermission::Denied`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationPermission {
    Granted,
    Denied,
}

impl NotificationPermission {
    pub fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Produce the safe in-app fallback for a denied permission. The action and
    /// all visible fields are preserved; nothing is dropped.
    pub fn fallback(&self, request: &NotificationRequest) -> InAppNotification {
        self.fallback_with(request, FallbackReason::PermissionDenied)
    }

    /// As [`Self::fallback`], with an explicit reason (e.g.
    /// [`FallbackReason::Unsupported`] on a platform without notifications).
    pub fn fallback_with(
        &self,
        request: &NotificationRequest,
        reason: FallbackReason,
    ) -> InAppNotification {
        let _ = self; // fallback content is identical for either permission
        InAppNotification {
            title: request.title.clone(),
            body: request.body.clone(),
            tone: request.tone,
            action: request.action.clone(),
            reason,
        }
    }

    /// Resolve a request into a typed app event plus a visible route. The event
    /// is produced **before** branching on permission: both routes carry the
    /// exact same typed event, so denial cannot lose the action.
    pub fn deliver(&self, request: NotificationRequest) -> NotificationDelivery {
        let event = request.action.to_typed_event();
        let route = match self {
            Self::Granted => DeliveryRoute::Os,
            Self::Denied => DeliveryRoute::InApp(self.fallback(&request)),
        };
        NotificationDelivery { event, route }
    }
}

/// Where the visible notice was routed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryRoute {
    /// Handed to the OS notification center (host adapter's responsibility).
    Os,
    /// Permission denied/unsupported: rendered safely in-app.
    InApp(InAppNotification),
}

/// Result of resolving a notification request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationDelivery {
    /// The typed app event to re-dispatch. Always present, on every route.
    pub event: TypedEvent,
    pub route: DeliveryRoute,
}

impl NotificationDelivery {
    pub fn is_in_app_fallback(&self) -> bool {
        matches!(self.route, DeliveryRoute::InApp(_))
    }

    /// The fallback notice, when the OS route was unavailable.
    pub fn in_app_notice(&self) -> Option<&InAppNotification> {
        match &self.route {
            DeliveryRoute::InApp(notice) => Some(notice),
            DeliveryRoute::Os => None,
        }
    }
}
