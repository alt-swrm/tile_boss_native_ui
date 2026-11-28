//! Background thumbnail decoding with a main-thread cache.
//!
//! A few worker threads decode (newest request first, so what's on screen
//! now wins over what scrolled past); results come back through the GLib
//! main loop and become cairo surfaces.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use crate::tk::draw::Surface;

type Key = (String, u32);

enum Entry {
    Ready(Rc<Surface>),
    Failed,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Key, Entry>,
    order: VecDeque<Key>,
    waiters: HashMap<Key, Vec<Box<dyn FnOnce()>>>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

const CAPACITY: usize = 800;

struct Queue {
    jobs: Mutex<Vec<Key>>,
    cv: Condvar,
}

fn queue() -> &'static Arc<Queue> {
    static Q: OnceLock<Arc<Queue>> = OnceLock::new();
    Q.get_or_init(|| {
        let q = Arc::new(Queue {
            jobs: Mutex::new(Vec::new()),
            cv: Condvar::new(),
        });
        let n = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 6);
        for _ in 0..n {
            let q = q.clone();
            std::thread::spawn(move || worker(q));
        }
        q
    })
}

fn worker(q: Arc<Queue>) {
    loop {
        let key = {
            let mut jobs = q.jobs.lock().unwrap();
            loop {
                if let Some(k) = jobs.pop() {
                    break k;
                }
                jobs = q.cv.wait(jobs).unwrap();
            }
        };
        let result = tile_core::browse::thumbnail(std::path::Path::new(&key.0), key.1)
            .map(|img| (img.width(), img.height(), img.into_raw()))
            .map_err(|e| e.to_string());
        crate::tk::sys::idle_once(move || deliver(key, result));
    }
}

fn deliver(key: Key, result: Result<(u32, u32, Vec<u8>), String>) {
    let waiters = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let entry = match result {
            Ok((w, h, rgba)) => Entry::Ready(Rc::new(Surface::from_rgba(w, h, &rgba))),
            Err(_) => Entry::Failed,
        };
        c.entries.insert(key.clone(), entry);
        c.order.push_back(key.clone());
        while c.order.len() > CAPACITY {
            if let Some(old) = c.order.pop_front() {
                c.entries.remove(&old);
            }
        }
        c.waiters.remove(&key).unwrap_or_default()
    });
    for w in waiters {
        w();
    }
}

/// State of a thumbnail request.
pub enum Thumb {
    Ready(Rc<Surface>),
    Pending,
    Failed,
}

/// The thumbnail of `path` (longest side `side`), or start decoding it and
/// call `ready` once it's there.
pub fn get(path: &str, side: u32, ready: impl FnOnce() + 'static) -> Thumb {
    let key = (path.to_string(), side);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        match c.entries.get(&key) {
            Some(Entry::Ready(s)) => return Thumb::Ready(s.clone()),
            Some(Entry::Failed) => return Thumb::Failed,
            None => {}
        }
        let first = !c.waiters.contains_key(&key);
        c.waiters
            .entry(key.clone())
            .or_default()
            .push(Box::new(ready));
        if first {
            let q = queue();
            q.jobs.lock().unwrap().push(key);
            q.cv.notify_one();
        } else {
            // Asked again (scrolled back into view): move it to the front.
            let q = queue();
            let mut jobs = q.jobs.lock().unwrap();
            if let Some(i) = jobs.iter().position(|k| *k == key) {
                let k = jobs.remove(i);
                jobs.push(k);
            }
        }
        Thumb::Pending
    })
}

/// Drop queued (not started) requests, e.g. after leaving a folder.
pub fn cancel_pending() {
    let dropped: Vec<Key> = std::mem::take(&mut *queue().jobs.lock().unwrap());
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        for k in dropped {
            c.waiters.remove(&k);
        }
    });
}
