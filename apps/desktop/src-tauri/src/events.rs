//! Live events for `subscribe_events`. Publishing only queues: a thread of its own delivers, so a slow or
//! broken listener never delays or changes a decision.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use sentinel_types::{
    EventCategory, EventEnvelope, ListApprovalsRequest, SecurityEvent, SubscribeEventsRequest,
};

use crate::Slot;

/// Where one subscription's events go. `Err` removes the subscription.
pub type Sink = Box<dyn Fn(&EventEnvelope) -> Result<(), ()> + Send>;

type Subscribers = Arc<Mutex<BTreeMap<u32, (SubscribeEventsRequest, Sink)>>>;

pub(crate) struct EventHub {
    queue: Sender<EventEnvelope>,
    subscribers: Subscribers,
    next: AtomicU32,
}

/// `sessionId` filters every envelope; `categories` filters security events only.
fn wanted(filter: &SubscribeEventsRequest, envelope: &EventEnvelope) -> bool {
    let session = match envelope {
        EventEnvelope::SecurityEvent(e) => {
            if filter
                .categories
                .as_ref()
                .is_some_and(|c| !c.contains(&e.category))
            {
                return false;
            }
            e.session_id.as_deref()
        }
        EventEnvelope::ApprovalChanged(a) => Some(a.session_id.as_str()),
        EventEnvelope::SessionChanged(s) => Some(s.id.as_str()),
        EventEnvelope::LocalModelChanged(_) => None,
    };
    filter
        .session_id
        .as_deref()
        .is_none_or(|id| session == Some(id))
}

impl Default for EventHub {
    fn default() -> Self {
        let (queue, events) = channel::<EventEnvelope>();
        let subscribers = Subscribers::default();
        let delivery = Arc::clone(&subscribers);
        // Ends when the hub, and with it the sender, is dropped.
        std::thread::spawn(move || {
            for event in events {
                if let Ok(mut all) = delivery.lock() {
                    all.retain(|_, (filter, sink)| !wanted(filter, &event) || sink(&event).is_ok());
                }
            }
        });
        Self {
            queue,
            subscribers,
            next: AtomicU32::new(1),
        }
    }
}

impl EventHub {
    pub(crate) fn subscribe(&self, filter: SubscribeEventsRequest, sink: Sink) -> Option<u32> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.subscribers.lock().ok()?.insert(id, (filter, sink));
        Some(id)
    }

    pub(crate) fn unsubscribe(&self, id: u32) {
        if let Ok(mut all) = self.subscribers.lock() {
            all.remove(&id);
        }
    }

    pub(crate) fn publish(&self, envelope: EventEnvelope) {
        let _ = self.queue.send(envelope);
    }

    /// A stored event. An approval event also sends the approval as it is now.
    pub(crate) fn recorded(&self, event: &SecurityEvent, slot: &Slot) {
        self.publish(EventEnvelope::SecurityEvent(event.clone()));
        if event.category != EventCategory::Approval {
            return;
        }
        let id = event
            .details
            .as_ref()
            .and_then(|d| d.get("approvalId"))
            .and_then(|v| v.as_str());
        let authorizer = slot.read().ok().and_then(|s| s.clone());
        if let (Some(id), Some(authorizer)) = (id, authorizer) {
            let all = authorizer.list_approvals(&ListApprovalsRequest {
                status: None,
                session_id: None,
            });
            if let Some(approval) = all.into_iter().find(|a| a.id == id) {
                self.publish(EventEnvelope::ApprovalChanged(approval));
            }
        }
    }
}
