use super::{DemoRewriter, RewriteInterests};
use std::cell::{RefCell, RefMut};
use std::rc::Rc;

// Each individual interest occupies one bit. Keep registration order per bit.
const SLOTS: usize = (u32::BITS - RewriteInterests::all().bits().leading_zeros()) as usize;

pub(super) struct Registry<'a> {
    handlers: Vec<Rc<RefCell<dyn DemoRewriter + 'a>>>,
    subscribers: [Vec<usize>; SLOTS],
    interests: RewriteInterests,
}

impl<'a> Registry<'a> {
    pub fn new() -> Self {
        Self {
            handlers: Vec::new(),
            subscribers: Default::default(),
            interests: RewriteInterests::empty(),
        }
    }

    pub fn register(&mut self, handler: Rc<RefCell<dyn DemoRewriter + 'a>>) {
        let interests = handler.borrow().interests() & RewriteInterests::all();
        self.interests |= interests;
        for flag in interests.iter() {
            self.subscribers[flag.bits().trailing_zeros() as usize].push(self.handlers.len());
        }
        self.handlers.push(handler);
    }

    pub fn has(&self, interests: RewriteInterests) -> bool {
        self.interests.intersects(interests)
    }

    pub fn entity_rewriter(&self, index: usize) -> RefMut<'_, dyn DemoRewriter + 'a> {
        let slot = RewriteInterests::ENTITY_FIELDS.bits().trailing_zeros() as usize;
        self.handlers[self.subscribers[slot][index]].borrow_mut()
    }

    pub fn subscribers(
        &self,
        flag: RewriteInterests,
    ) -> impl Iterator<Item = RefMut<'_, dyn DemoRewriter + 'a>> {
        debug_assert!(flag.bits().is_power_of_two());
        self.subscribers[flag.bits().trailing_zeros() as usize]
            .iter()
            .map(|&i| self.handlers[i].borrow_mut())
    }
}
