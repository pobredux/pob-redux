// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Input-only windows that start window moves and resizes: a press inside Chromium leaves it a pointer grab the window manager cannot break.

use std::{
  cell::{Cell, RefCell},
  collections::HashMap,
  os::raw::{c_int, c_long, c_uint, c_ulong},
};

use gtk::glib::ffi as glib_ffi;
use tauri_runtime::dpi::PhysicalSize;
use x11_dl::xlib;

use crate::webview::DragRegion;

use super::utils::{self, with_x11};

const MOVE: c_long = 8;
const EDGE: f64 = 5.0;
const CORNER: f64 = 12.0;
const DRAG_THRESHOLD: c_int = 4;
const DOUBLE_CLICK_MS: c_ulong = 400;

// X cursor font shapes, in the EWMH order of the edges.
const EDGE_CURSORS: [c_uint; 8] = [134, 138, 136, 96, 14, 16, 12, 70];

#[derive(Clone, Copy)]
enum Action {
  Move { maximizable: bool },
  Resize(c_long),
  Host,
}

#[derive(Clone, Copy)]
struct Target {
  toplevel: c_ulong,
  action: Action,
}

#[derive(Clone, Copy)]
struct Press {
  window: c_ulong,
  x: c_int,
  y: c_int,
  time: c_ulong,
}

thread_local! {
  static TARGETS: RefCell<HashMap<c_ulong, Target>> = RefCell::new(HashMap::new());
  static PRESS: Cell<Option<Press>> = const { Cell::new(None) };
  static LAST_CLICK: Cell<Option<Press>> = const { Cell::new(None) };
  static WATCHING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Caption {
  container: c_ulong,
  toplevel: c_ulong,
  edges: RefCell<Vec<c_ulong>>,
  drags: RefCell<Vec<c_ulong>>,
  shown_drags: Cell<usize>,
}

impl Caption {
  pub(crate) fn new(container: c_ulong, toplevel: c_ulong) -> Self {
    Self {
      container,
      toplevel,
      edges: RefCell::new(Vec::new()),
      drags: RefCell::new(Vec::new()),
      shown_drags: Cell::new(0),
    }
  }

  /// `drags` are in device pixels of the container.
  pub(crate) fn update(
    &self,
    size: PhysicalSize<u32>,
    scale: f64,
    edges: bool,
    maximizable: bool,
    drags: &[[i32; 4]],
  ) {
    with_x11((), |xlib, display| unsafe {
      watch_events(xlib, display);
      if target(self.container).is_none() {
        register(self.container, self.toplevel, Action::Host);
        (xlib.XSelectInput)(
          display,
          self.container,
          xlib::ExposureMask | xlib::StructureNotifyMask | xlib::FocusChangeMask,
        );
      }

      let mut drag_windows = self.drags.borrow_mut();
      while drag_windows.len() < drags.len() {
        let window = create_input_window(xlib, display, self.container, 0);
        drag_windows.push(window);
      }
      for (index, &window) in drag_windows.iter().enumerate() {
        if let Some(&[x, y, width, height]) = drags.get(index) {
          register(window, self.toplevel, Action::Move { maximizable });
          (xlib.XMoveResizeWindow)(display, window, x, y, width.max(1) as u32, height.max(1) as u32);
          (xlib.XMapRaised)(display, window);
        } else if index < self.shown_drags.get() {
          (xlib.XUnmapWindow)(display, window);
        }
      }
      self.shown_drags.set(drags.len());

      let mut edge_windows = self.edges.borrow_mut();
      if edges && edge_windows.is_empty() {
        for (action, shape) in EDGE_CURSORS.iter().enumerate() {
          let cursor = (xlib.XCreateFontCursor)(display, *shape);
          let window = create_input_window(xlib, display, self.container, cursor);
          (xlib.XFreeCursor)(display, cursor);
          register(window, self.toplevel, Action::Resize(action as c_long));
          edge_windows.push(window);
        }
      }
      for (window, [x, y, width, height]) in edge_windows.iter().zip(edge_layout(size, scale)) {
        if edges {
          (xlib.XMoveResizeWindow)(display, *window, x, y, width.max(1) as u32, height.max(1) as u32);
          (xlib.XMapRaised)(display, *window);
        } else {
          (xlib.XUnmapWindow)(display, *window);
        }
      }
    });
  }
}

impl Drop for Caption {
  fn drop(&mut self) {
    // The windows go with the container; only forget them here, since they may already be gone.
    TARGETS.with(|targets| {
      let mut targets = targets.borrow_mut();
      targets.remove(&self.container);
      for window in self.edges.get_mut().iter().chain(self.drags.get_mut().iter()) {
        targets.remove(window);
      }
    });
  }
}

pub(crate) fn drag_rects(regions: &[DragRegion], scale: f64, offset: (i32, i32)) -> Vec<[i32; 4]> {
  let mut rects: Vec<[i32; 4]> = regions
    .iter()
    .filter(|region| region.draggable)
    .map(|region| [region.x, region.y, region.width, region.height])
    .collect();
  for hole in regions.iter().filter(|region| !region.draggable) {
    let hole = [hole.x, hole.y, hole.width, hole.height];
    rects = rects.into_iter().flat_map(|rect| subtract(rect, hole)).collect();
  }
  rects
    .into_iter()
    .map(|[x, y, width, height]| {
      let left = (x as f64 * scale).round() as i32;
      let top = (y as f64 * scale).round() as i32;
      let right = ((x + width) as f64 * scale).round() as i32;
      let bottom = ((y + height) as f64 * scale).round() as i32;
      [left + offset.0, top + offset.1, right - left, bottom - top]
    })
    .filter(|[_, _, width, height]| *width > 0 && *height > 0)
    .collect()
}

fn subtract(rect: [i32; 4], hole: [i32; 4]) -> Vec<[i32; 4]> {
  let [x, y, w, h] = rect;
  let (right, bottom) = (x + w, y + h);
  let left = hole[0].max(x);
  let top = hole[1].max(y);
  let hole_right = (hole[0] + hole[2]).min(right);
  let hole_bottom = (hole[1] + hole[3]).min(bottom);
  if left >= hole_right || top >= hole_bottom {
    return vec![rect];
  }
  let mut pieces = Vec::with_capacity(4);
  if top > y {
    pieces.push([x, y, w, top - y]);
  }
  if hole_bottom < bottom {
    pieces.push([x, hole_bottom, w, bottom - hole_bottom]);
  }
  if left > x {
    pieces.push([x, top, left - x, hole_bottom - top]);
  }
  if hole_right < right {
    pieces.push([hole_right, top, right - hole_right, hole_bottom - top]);
  }
  pieces
}

fn edge_layout(size: PhysicalSize<u32>, scale: f64) -> [[i32; 4]; 8] {
  let (w, h) = (size.width as i32, size.height as i32);
  let e = (EDGE * scale).round() as i32;
  let c = (CORNER * scale).round() as i32;
  [
    [0, 0, c, c],
    [c, 0, w - 2 * c, e],
    [w - c, 0, c, c],
    [w - e, c, e, h - 2 * c],
    [w - c, h - c, c, c],
    [c, h - e, w - 2 * c, e],
    [0, h - c, c, c],
    [0, c, e, h - 2 * c],
  ]
}

fn register(window: c_ulong, toplevel: c_ulong, action: Action) {
  TARGETS.with(|targets| {
    targets.borrow_mut().insert(window, Target { toplevel, action });
  });
}

unsafe fn create_input_window(
  xlib: &xlib::Xlib,
  display: *mut xlib::Display,
  parent: c_ulong,
  cursor: c_ulong,
) -> c_ulong {
  let mut attributes: xlib::XSetWindowAttributes = unsafe { std::mem::zeroed() };
  attributes.event_mask =
    xlib::ButtonPressMask | xlib::ButtonReleaseMask | xlib::Button1MotionMask;
  let mut mask = xlib::CWEventMask;
  if cursor != 0 {
    attributes.cursor = cursor;
    mask |= xlib::CWCursor;
  }
  unsafe {
    (xlib.XCreateWindow)(
      display,
      parent,
      0,
      0,
      1,
      1,
      0,
      0,
      xlib::InputOnly as c_uint,
      std::ptr::null_mut(),
      mask,
      &mut attributes,
    )
  }
}

unsafe fn watch_events(xlib: &xlib::Xlib, display: *mut xlib::Display) {
  if WATCHING.replace(true) {
    return;
  }
  unsafe {
    let channel = glib_ffi::g_io_channel_unix_new((xlib.XConnectionNumber)(display));
    glib_ffi::g_io_add_watch(channel, glib_ffi::G_IO_IN, Some(readable), std::ptr::null_mut());
  }
}

unsafe extern "C" fn readable(
  _channel: *mut glib_ffi::GIOChannel,
  _condition: glib_ffi::GIOCondition,
  _data: glib_ffi::gpointer,
) -> glib_ffi::gboolean {
  pump();
  glib_ffi::GTRUE
}

pub(super) fn pump() {
  let events = with_x11(Vec::new(), |xlib, display| unsafe {
    let mut events = Vec::new();
    while (xlib.XPending)(display) > 0 {
      let mut event: xlib::XEvent = std::mem::zeroed();
      (xlib.XNextEvent)(display, &mut event);
      events.push(event);
    }
    events
  });
  for event in events {
    handle(&event);
  }
}

pub(super) fn is_watching() -> bool {
  WATCHING.get()
}

fn target(window: c_ulong) -> Option<Target> {
  TARGETS.with(|targets| targets.borrow().get(&window).copied())
}

fn handle(event: &xlib::XEvent) {
  match event.get_type() {
    xlib::ButtonPress => {
      let button = unsafe { event.button };
      let Some(target) = target(button.window) else {
        return;
      };
      let press = Press {
        window: button.window,
        x: button.x_root,
        y: button.y_root,
        time: button.time,
      };
      match (target.action, button.button) {
        (Action::Resize(edge), 1) => utils::start_move_resize(target.toplevel, edge, press.x, press.y),
        (Action::Move { maximizable }, 1) => {
          let double = LAST_CLICK.take().is_some_and(|last| {
            press.time.wrapping_sub(last.time) <= DOUBLE_CLICK_MS
              && (press.x - last.x).abs() <= DRAG_THRESHOLD
              && (press.y - last.y).abs() <= DRAG_THRESHOLD
          });
          if double {
            PRESS.set(None);
            if maximizable {
              utils::toggle_maximized(target.toplevel);
            }
          } else {
            PRESS.set(Some(press));
          }
        }
        (Action::Move { .. }, 3) => utils::show_window_menu(target.toplevel, press.x, press.y),
        _ => {}
      }
    }
    xlib::MotionNotify => {
      let motion = unsafe { event.motion };
      let Some(press) = PRESS.get().filter(|press| press.window == motion.window) else {
        return;
      };
      if (motion.x_root - press.x).abs() <= DRAG_THRESHOLD
        && (motion.y_root - press.y).abs() <= DRAG_THRESHOLD
      {
        return;
      }
      PRESS.set(None);
      LAST_CLICK.set(None);
      if let Some(target) = target(press.window) {
        utils::start_move_resize(target.toplevel, MOVE, press.x, press.y);
      }
    }
    xlib::ButtonRelease => {
      let button = unsafe { event.button };
      if button.button == 1 && let Some(press) = PRESS.take() {
        LAST_CLICK.set(Some(press));
      }
    }
    // The window manager hands focus back to GTK's focus window (on maximize, say), where Chromium never sees the keys.
    xlib::FocusOut => {
      let focus = unsafe { event.focus_change };
      if focus.mode == xlib::NotifyNormal
        && let Some(Target { toplevel, action: Action::Host }) = target(focus.window)
      {
        refocus_browser(focus.window, toplevel);
      }
    }
    _ => {}
  }
}

fn refocus_browser(container: c_ulong, toplevel: c_ulong) {
  with_x11((), |xlib, display| unsafe {
    let (mut focused, mut revert) = (0, 0);
    (xlib.XGetInputFocus)(display, &mut focused, &mut revert);
    if focused <= 1
      || !is_within(xlib, display, focused, toplevel)
      || is_within(xlib, display, focused, container)
    {
      return;
    }
    let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
    if (xlib.XQueryTree)(display, container, &mut root, &mut parent, &mut children, &mut count) == 0 {
      return;
    }
    let windows = if children.is_null() {
      &[][..]
    } else {
      std::slice::from_raw_parts(children, count as usize)
    };
    let browser = windows.iter().rev().copied().find(|&window| {
      let mut attributes: xlib::XWindowAttributes = std::mem::zeroed();
      (xlib.XGetWindowAttributes)(display, window, &mut attributes) != 0
        && attributes.class == xlib::InputOutput
        && attributes.map_state == xlib::IsViewable
    });
    if !children.is_null() {
      (xlib.XFree)(children.cast());
    }
    if let Some(browser) = browser {
      (xlib.XSetInputFocus)(display, browser, xlib::RevertToParent, xlib::CurrentTime);
    }
  });
}

unsafe fn is_within(
  xlib: &xlib::Xlib,
  display: *mut xlib::Display,
  mut window: c_ulong,
  ancestor: c_ulong,
) -> bool {
  loop {
    if window == ancestor {
      return true;
    }
    let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
    if unsafe { (xlib.XQueryTree)(display, window, &mut root, &mut parent, &mut children, &mut count) } == 0 {
      return false;
    }
    if !children.is_null() {
      unsafe { (xlib.XFree)(children.cast()) };
    }
    if parent == 0 || parent == root {
      return false;
    }
    window = parent;
  }
}
