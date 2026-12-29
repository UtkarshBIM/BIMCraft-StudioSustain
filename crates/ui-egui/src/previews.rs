//! The pictures of families and sections the Type Selector shows ([`bimcraft_core::preview`]): drawn on a thread as they are first
//! seen, kept, and drawn again once the project's types, materials or families change, the old one shown until then.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bimcraft_core::model::Model;
use bimcraft_core::preview::{Library, Preview, Stamp};
use egui::{ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions, pos2, vec2};

/// How big a preview is made, pixels a side: twice the biggest it is shown.
const SIDE: u32 = 112;
/// The most kept: past them all are let go, and those shown drawn again.
const MOST: usize = 512;
/// The most drawn by one thread, so a list scrolled past soon draws what it stopped at.
const BATCH: usize = 12;

/// A type: its category, its family where it is one's, and its name.
pub(crate) type Key = (String, Option<String>, String);

/// What a thread has drawn, as it draws it.
type Drawn = Receiver<(Key, Option<Preview>)>;

#[derive(Default)]
pub(crate) struct Previews {
    stamp: Option<Stamp>,
    /// Goes up as what they are drawn of changes.
    age: u64,
    /// Each drawn, and at what age: none, it has no picture.
    drawn: HashMap<Key, (u64, Option<TextureHandle>)>,
    /// What was asked for since the last thread started.
    wanted: BTreeSet<Key>,
    /// The thread that draws, and the age of what it draws of.
    job: Option<(u64, Drawn)>,
}

impl Previews {
    /// The picture of `key`, if it is drawn yet; asked for if it isn't.
    pub(crate) fn of(&mut self, ctx: &Context, model: &Model, key: &Key) -> Option<TextureHandle> {
        self.pump(ctx, model);
        let kept = self.drawn.get(key);
        if kept.is_none_or(|(age, _)| *age != self.age) {
            // Another frame starts a thread on it, or the thread that runs asks for one as it ends.
            if self.wanted.insert(key.clone()) {
                ctx.request_repaint();
            }
        }
        kept.and_then(|(_, t)| t.clone())
    }

    /// How many pictures are drawn and up to date.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> usize {
        self.drawn.values().filter(|(age, t)| *age == self.age && t.is_some()).count()
    }

    /// Takes what the thread has drawn, and starts one on what is wanted when none runs.
    fn pump(&mut self, ctx: &Context, model: &Model) {
        if !self.stamp.as_ref().is_some_and(|s| s.holds(model)) {
            self.stamp = Some(Stamp::of(model));
            self.age += 1;
        }
        let mut done = false;
        if let Some((age, rx)) = &self.job {
            loop {
                match rx.try_recv() {
                    Ok((key, preview)) => {
                        let texture = preview.map(|p| {
                            let side = p.side as usize;
                            let image = ColorImage::from_rgba_unmultiplied([side, side], &p.rgba);
                            ctx.load_texture(format!("preview {key:?}"), image, TextureOptions::LINEAR)
                        });
                        self.wanted.remove(&key);
                        self.drawn.insert(key, (*age, texture));
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                }
            }
        }
        if done {
            self.job = None;
        }
        if self.job.is_some() || self.wanted.is_empty() {
            return;
        }
        if self.drawn.len() > MOST {
            self.drawn.clear();
        }
        let batch: Vec<Key> = std::mem::take(&mut self.wanted).into_iter().take(BATCH).collect();
        let (tx, rx) = channel();
        let library = Library::of(model);
        let ctx = ctx.clone();
        let made = std::thread::Builder::new().name("previews".into()).spawn(move || {
            for key in batch {
                // A family that fails has no picture, and the rest have theirs.
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| library.draw(&key.0, key.1.as_deref(), &key.2, SIDE)));
                if tx.send((key, drawn.ok().flatten())).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            // Ended before the window looks again.
            drop(tx);
            ctx.request_repaint();
        });
        if made.is_ok() {
            self.job = Some((self.age, rx));
        }
    }
}

/// `texture` filling `rect`.
pub(crate) fn paint(p: &Painter, rect: Rect, texture: &TextureHandle) {
    p.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
}

/// How big a row's picture is in the Type Selector's list.
pub(crate) const ROW: egui::Vec2 = vec2(36.0, 36.0);
