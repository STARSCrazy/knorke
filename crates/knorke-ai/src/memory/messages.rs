// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/messages.rs.
use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Tick, Writer};

use super::{Fact, Pos, ZeroCapacity};

/// One message: a fact on its way from a sender to receivers.
///
/// A message is a plain value. After [`Outbox::due`] hands it out, the caller
/// may change it (for example refresh `pos` and `seen_at` from its current
/// fact) before routing it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Message {
    /// The game's own kind number (becomes the fact's kind).
    pub kind: u32,
    /// What the message is about (becomes the fact's subject).
    pub subject: u32,
    /// Where the subject was.
    pub pos: Pos,
    /// When the subject was observed.
    pub seen_at: Tick,
    /// Free for the game.
    pub strength: u32,
    /// Free for the game.
    pub data: u32,
    /// Who sent it (an id of the game).
    pub sender: u32,
    /// Not 0: [`Outbox::sender_gone`] keeps this message (a noise stays, a
    /// radio call is lost).
    pub keep_if_sender_gone: u8,
}

impl Message {
    /// The fact this message tells, with the given `source`.
    pub fn to_fact(&self, source: u8) -> Fact {
        Fact {
            subject: self.subject,
            kind: self.kind,
            pos: self.pos,
            seen_at: self.seen_at,
            strength: self.strength,
            data: self.data,
            source,
        }
    }
}

/// Why [`Outbox::post`] said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refused {
    /// The outbox holds as many messages as its capacity.
    Full,
    /// The last accepted post is younger than the cooldown.
    Cooldown,
}

/// What an [`Outbox`] or [`Inbox`] call did, for debugging: the record of
/// their `*_traced` calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageTrace {
    /// [`Outbox::post`] accepted the message.
    Posted {
        /// The message.
        msg: Message,
        /// When it becomes due (`now + delay`).
        due_at: Tick,
    },
    /// [`Outbox::post`] refused the message.
    Refused {
        /// The message.
        msg: Message,
        /// Why.
        why: Refused,
    },
    /// [`Inbox::push`] took the message.
    Queued {
        /// The message.
        msg: Message,
        /// When it may be taken.
        arrive_at: Tick,
    },
    /// A message was lost: a full inbox dropped it (the one arriving latest,
    /// or the new one), or [`Outbox::sender_gone`] did.
    Dropped {
        /// The message.
        msg: Message,
    },
    /// The message was handed out (`due*`, `take_due*`).
    Delivered {
        /// The message.
        msg: Message,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Posted {
    msg: Message,
    at: Tick,
    delay: u32,
}

/// The messages one sender has posted and that are not yet delivered, with a
/// cooldown between posts. Fixed capacity.
#[derive(Clone, Debug)]
pub struct Outbox {
    pub(super) items: Vec<Posted>,
    pub(super) capacity: usize,
    last_post: Option<Tick>,
}

impl Outbox {
    /// An empty outbox for at most `capacity` messages.
    pub fn new(capacity: usize) -> Result<Self, ZeroCapacity> {
        if capacity == 0 {
            return Err(ZeroCapacity);
        }
        Ok(Self {
            items: Vec::with_capacity(capacity),
            capacity,
            last_post: None,
        })
    }

    /// Posts `msg` at time `now`; it becomes due after `delay`. Refused with
    /// [`Refused::Full`] if the outbox is full, else with
    /// [`Refused::Cooldown`] if the last accepted post is less than
    /// `cooldown` old. The first post never waits for the cooldown.
    pub fn post(
        &mut self,
        now: Tick,
        msg: Message,
        delay: u32,
        cooldown: u32,
    ) -> Result<(), Refused> {
        self.post_traced(now, msg, delay, cooldown, &mut NoopSink)
    }

    /// [`Outbox::post`] with a trace: [`MessageTrace::Posted`] or
    /// [`MessageTrace::Refused`].
    pub fn post_traced<S: Sink<MessageTrace>>(
        &mut self,
        now: Tick,
        msg: Message,
        delay: u32,
        cooldown: u32,
        sink: &mut S,
    ) -> Result<(), Refused> {
        let refused = if self.items.len() >= self.capacity {
            Some(Refused::Full)
        } else if let Some(last) = self.last_post
            && now.age(last) < u64::from(cooldown)
        {
            Some(Refused::Cooldown)
        } else {
            None
        };
        if let Some(why) = refused {
            if sink.enabled() {
                sink.emit(MessageTrace::Refused { msg, why });
            }
            return Err(why);
        }
        self.items.push(Posted {
            msg,
            at: now,
            delay,
        });
        self.last_post = Some(now);
        if sink.enabled() {
            sink.emit(MessageTrace::Posted {
                msg,
                due_at: now.after(u64::from(delay)),
            });
        }
        Ok(())
    }

    /// Moves every message whose age is at least its own delay to the end of
    /// `out`, in post order.
    pub fn due(&mut self, now: Tick, out: &mut Vec<Message>) {
        self.due_traced(now, out, &mut NoopSink);
    }

    /// [`Outbox::due`] with a trace: [`MessageTrace::Delivered`] for each
    /// message moved.
    pub fn due_traced<S: Sink<MessageTrace>>(
        &mut self,
        now: Tick,
        out: &mut Vec<Message>,
        sink: &mut S,
    ) {
        self.due_max_traced(now, usize::MAX, out, sink);
    }

    /// Like [`Outbox::due`], but moves at most `max` messages (the first in
    /// post order); the rest stay pending, due or not.
    pub fn due_max(&mut self, now: Tick, max: usize, out: &mut Vec<Message>) {
        self.due_max_traced(now, max, out, &mut NoopSink);
    }

    /// [`Outbox::due_max`] with a trace: [`MessageTrace::Delivered`] for
    /// each message moved.
    pub fn due_max_traced<S: Sink<MessageTrace>>(
        &mut self,
        now: Tick,
        max: usize,
        out: &mut Vec<Message>,
        sink: &mut S,
    ) {
        let mut moved = 0;
        self.items.retain(|p| {
            let due = moved < max && now.age(p.at) >= u64::from(p.delay);
            if due {
                out.push(p.msg);
                moved += 1;
                if sink.enabled() {
                    sink.emit(MessageTrace::Delivered { msg: p.msg });
                }
            }
            !due
        });
    }

    /// The sender is gone: drops every message not marked
    /// `keep_if_sender_gone`. The cooldown keeps running.
    pub fn sender_gone(&mut self) {
        self.sender_gone_traced(&mut NoopSink);
    }

    /// [`Outbox::sender_gone`] with a trace: [`MessageTrace::Dropped`] for
    /// each message dropped, in post order.
    pub fn sender_gone_traced<S: Sink<MessageTrace>>(&mut self, sink: &mut S) {
        self.items.retain(|p| {
            let keep = p.msg.keep_if_sender_gone != 0;
            if !keep && sink.enabled() {
                sink.emit(MessageTrace::Dropped { msg: p.msg });
            }
            keep
        });
    }

    /// Number of messages waiting.
    pub fn pending(&self) -> usize {
        self.items.len()
    }

    /// Drops all messages. The cooldown keeps running.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// The arrival time of a message sent at `now`: `now + base + distance *
/// per_unit`, saturating.
pub fn arrival(now: Tick, base: u32, distance: u32, per_unit: u32) -> Tick {
    now.after(u64::from(base) + u64::from(distance) * u64::from(per_unit))
}

/// The messages on their way to one receiver, each with its arrival time.
/// Fixed capacity.
#[derive(Clone, Debug)]
pub struct Inbox {
    pub(super) items: Vec<(Message, Tick)>,
    pub(super) capacity: usize,
}

impl Inbox {
    /// An empty inbox for at most `capacity` messages.
    pub fn new(capacity: usize) -> Result<Self, ZeroCapacity> {
        if capacity == 0 {
            return Err(ZeroCapacity);
        }
        Ok(Self {
            items: Vec::with_capacity(capacity),
            capacity,
        })
    }

    /// Adds `msg`, to be taken from `arrive_at` on. When full, the message
    /// that arrives latest (a tie: the later slot) is dropped if the new one
    /// arrives strictly earlier, and the new one is appended (true);
    /// otherwise the new one is refused (false).
    #[must_use]
    pub fn push(&mut self, msg: Message, arrive_at: Tick) -> bool {
        self.push_traced(msg, arrive_at, &mut NoopSink)
    }

    /// [`Inbox::push`] with a trace: [`MessageTrace::Queued`] (after a
    /// [`MessageTrace::Dropped`] of the message arriving latest when full),
    /// or [`MessageTrace::Dropped`] of `msg` when it is refused.
    #[must_use]
    pub fn push_traced<S: Sink<MessageTrace>>(
        &mut self,
        msg: Message,
        arrive_at: Tick,
        sink: &mut S,
    ) -> bool {
        if self.items.len() >= self.capacity {
            let mut latest = 0;
            for (i, it) in self.items.iter().enumerate().skip(1) {
                if it.1 >= self.items[latest].1 {
                    latest = i;
                }
            }
            if arrive_at >= self.items[latest].1 {
                if sink.enabled() {
                    sink.emit(MessageTrace::Dropped { msg });
                }
                return false;
            }
            let (gone, _) = self.items.remove(latest);
            if sink.enabled() {
                sink.emit(MessageTrace::Dropped { msg: gone });
            }
        }
        self.items.push((msg, arrive_at));
        if sink.enabled() {
            sink.emit(MessageTrace::Queued { msg, arrive_at });
        }
        true
    }

    /// Moves every message whose arrival time has come
    /// (`arrive_at <= now`) to the end of `out`, in push order.
    pub fn take_due(&mut self, now: Tick, out: &mut Vec<Message>) {
        self.take_due_traced(now, out, &mut NoopSink);
    }

    /// [`Inbox::take_due`] with a trace: [`MessageTrace::Delivered`] for
    /// each message moved.
    pub fn take_due_traced<S: Sink<MessageTrace>>(
        &mut self,
        now: Tick,
        out: &mut Vec<Message>,
        sink: &mut S,
    ) {
        self.take_due_max_traced(now, usize::MAX, out, sink);
    }

    /// Like [`Inbox::take_due`], but moves at most `max` messages (the first
    /// in push order); the rest stay, due or not.
    pub fn take_due_max(&mut self, now: Tick, max: usize, out: &mut Vec<Message>) {
        self.take_due_max_traced(now, max, out, &mut NoopSink);
    }

    /// [`Inbox::take_due_max`] with a trace: [`MessageTrace::Delivered`]
    /// for each message moved.
    pub fn take_due_max_traced<S: Sink<MessageTrace>>(
        &mut self,
        now: Tick,
        max: usize,
        out: &mut Vec<Message>,
        sink: &mut S,
    ) {
        let mut moved = 0;
        self.items.retain(|(m, at)| {
            let due = moved < max && *at <= now;
            if due {
                out.push(*m);
                moved += 1;
                if sink.enabled() {
                    sink.emit(MessageTrace::Delivered { msg: *m });
                }
            }
            !due
        });
    }

    /// Number of messages waiting.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True if nothing waits.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Drops all messages.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

// Field order pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Message { kind, subject, pos, seen_at, strength, data, sender, keep_if_sender_gone };
}

// Field order pinned by `value_bytes::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Posted { msg, at, delay };
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports an outbox over its capacity
/// or with a post after `now` ([`MESSAGES_INVALID`](crate::invariants::MESSAGES_INVALID)); a
/// full outbox refuses a post and a post is stamped with the `now` it is given (the message's
/// own `seen_at` is the game's and not checked). Register with
/// `Invariants::add(MESSAGES_INVALID, every, ...)`.
pub fn check_outbox(o: &Outbox, now: Tick, v: &mut Violations<'_>) {
    let late = o
        .items
        .iter()
        .map(|p| p.at)
        .chain(o.last_post)
        .find(|&at| at > now);
    if let Some(at) = late {
        v.report(format!("outbox posted at {at}, after {now}"), None);
    }
    if o.items.len() > o.capacity {
        v.report(
            format!("outbox holds {}, capacity {}", o.items.len(), o.capacity),
            None,
        );
    }
}

/// Reports an inbox over its capacity
/// ([`MESSAGES_INVALID`](crate::invariants::MESSAGES_INVALID)); a full inbox drops the latest
/// arrival. Arrival times lie ahead by design and are not checked. Register with
/// `Invariants::add(MESSAGES_INVALID, every,
/// ...)`.
pub fn check_inbox(i: &Inbox, v: &mut Violations<'_>) {
    if i.items.len() > i.capacity {
        v.report(
            format!("inbox holds {}, capacity {}", i.items.len(), i.capacity),
            None,
        );
    }
}

/// Kind, subject, sender and the time the message was seen.
fn inspect_message(m: &Message, v: &mut dyn Visitor) {
    v.field("kind", m.kind);
    v.field("subject", m.subject);
    v.field("sender", m.sender);
    v.field("seen_at", m.seen_at);
}

/// Messages on their way, capacity, the time of the last post and (in detail) every message
/// with the time it was posted and its delay.
impl Inspect for Outbox {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("pending", self.items.len());
        v.field("capacity", self.capacity);
        if let Some(last) = self.last_post {
            v.field("last_post", last);
        }
        if v.wants_detail() {
            v.begin_list("messages");
            for p in &self.items {
                v.begin_object("");
                inspect_message(&p.msg, v);
                v.field("posted_at", p.at);
                v.field("delay", p.delay);
                v.end();
            }
            v.end();
        }
    }
}

/// Messages waiting, capacity and (in detail) every message with its arrival time.
impl Inspect for Inbox {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("len", self.items.len());
        v.field("capacity", self.capacity);
        if v.wants_detail() {
            v.begin_list("messages");
            for (m, at) in &self.items {
                v.begin_object("");
                inspect_message(m, v);
                v.field("arrive_at", *at);
                v.end();
            }
            v.end();
        }
    }
}

/// One sender's pending messages, capacity and cooldown. Restore reuses the buffer and
/// rejects a zero capacity or more messages than the capacity.
impl SnapshotValue for Outbox {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.capacity as u64));
        w.put(&self.items);
        w.put(&self.last_post);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut o = Outbox {
            items: Vec::new(),
            capacity: 1,
            last_post: None,
        };
        o.get_into(r)?;
        Ok(o)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let capacity = super::get_bounded(
            r,
            &mut self.items,
            SnapshotError::Invalid("knorke.ai: outbox capacity"),
        )?;
        match r.get() {
            Ok(last) => self.last_post = last,
            Err(e) => {
                self.items.clear();
                return Err(e);
            }
        }
        self.capacity = capacity;
        Ok(())
    }
}

/// One receiver's messages on their way, with the capacity. Restore reuses the buffer and
/// rejects a zero capacity or more messages than the capacity.
impl SnapshotValue for Inbox {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.capacity as u64));
        w.put(&self.items);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut i = Inbox {
            items: Vec::new(),
            capacity: 1,
        };
        i.get_into(r)?;
        Ok(i)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.capacity = super::get_bounded(
            r,
            &mut self.items,
            SnapshotError::Invalid("knorke.ai: inbox capacity"),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod value_bytes;
