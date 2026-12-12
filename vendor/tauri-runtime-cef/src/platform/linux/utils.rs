// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::{
  cell::{Cell, RefCell},
  ffi::CString,
  os::raw::{c_int, c_long, c_ulong},
  sync::LazyLock,
};
use x11_dl::xlib;

const NET_WM_STATE_REMOVE: c_long = 0;
const NET_WM_STATE_ADD: c_long = 1;
const NET_ACTIVE_WINDOW_SOURCE_PAGER: c_long = 2;
const NET_WM_MOVERESIZE_SOURCE_APPLICATION: c_long = 1;
const NET_WM_STATE_TOGGLE: c_long = 2;
const VIRTUAL_CORE_POINTER: c_long = 2;
const CURRENT_TIME: c_long = 0;
const CLIENT_MESSAGE: i32 = 33;
const SUBSTRUCTURE_REDIRECT_MASK: c_long = 1 << 20;
const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;

static XLIB: LazyLock<Option<xlib::Xlib>> = LazyLock::new(|| xlib::Xlib::open().ok());

struct Display(*mut xlib::Display);

thread_local! {
  static DISPLAY: RefCell<Option<Display>> = const { RefCell::new(None) };
  static PUMP_QUEUED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn with_cef_display<R>(
  default: R,
  f: impl FnOnce(&xlib::Xlib, *mut xlib::Display) -> R,
) -> R {
  let Some(xlib) = XLIB.as_ref() else {
    return default;
  };
  let display = cef::get_xdisplay() as *mut xlib::Display;
  if display.is_null() {
    return default;
  }

  let result = f(xlib, display);
  unsafe {
    (xlib.XFlush)(display);
  }
  result
}

pub(super) fn with_x11<R>(default: R, f: impl FnOnce(&xlib::Xlib, *mut xlib::Display) -> R) -> R {
  let Some(xlib) = XLIB.as_ref() else {
    return default;
  };

  DISPLAY.with(|cell| {
    let mut guard = cell.borrow_mut();
    if guard.is_none() {
      let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
      if display.is_null() {
        return default;
      }
      *guard = Some(Display(display));
    }

    let display = guard.as_ref().unwrap().0;
    let result = f(xlib, display);
    unsafe {
      (xlib.XFlush)(display);
      // A reply read for `f` can pull events into Xlib's queue, and the socket then stays quiet about them.
      if super::caption::is_watching()
        && (xlib.XEventsQueued)(display, 0) > 0
        && !PUMP_QUEUED.replace(true)
      {
        gtk::glib::idle_add_local_once(|| {
          PUMP_QUEUED.set(false);
          super::caption::pump();
        });
      }
    }
    result
  })
}

pub(super) fn atom(xlib: &xlib::Xlib, display: *mut xlib::Display, name: &str) -> c_ulong {
  let cname = CString::new(name).unwrap();
  unsafe { (xlib.XInternAtom)(display, cname.as_ptr(), 0) }
}

/// Ask the window manager to make `xid` the active window.
///
/// The source indication is `2` ("pager"): EWMH tells window managers to treat
/// those requests as if they came from the user, which is what gets past the
/// focus-stealing prevention that would otherwise turn the request into a
/// taskbar highlight. `1` ("application") would need a valid user input
/// timestamp we do not have when a window is created.
pub(super) fn activate_window(xid: c_ulong) {
  with_x11((), |xlib, display| {
    let net_active_window = atom(xlib, display, "_NET_ACTIVE_WINDOW");

    unsafe {
      (xlib.XRaiseWindow)(display, xid);

      let root = (xlib.XDefaultRootWindow)(display);
      let mut event: xlib::XEvent = std::mem::zeroed();
      event.client_message = xlib::XClientMessageEvent {
        type_: CLIENT_MESSAGE,
        serial: 0,
        send_event: 1,
        display,
        window: xid,
        message_type: net_active_window,
        format: 32,
        data: xlib::ClientMessageData::from([
          NET_ACTIVE_WINDOW_SOURCE_PAGER,
          CURRENT_TIME,
          // No requestor window: the request is about our own window.
          0,
          0,
          0,
        ]),
      };
      (xlib.XSendEvent)(
        display,
        root,
        0,
        SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
        &mut event,
      );
    }
  });
}

/// Starts an EWMH `_NET_WM_MOVERESIZE` for a press at `x`, `y` on the root window.
pub(super) fn start_move_resize(xid: c_ulong, action: c_long, x: c_int, y: c_int) {
  with_x11((), |xlib, display| unsafe {
    (xlib.XUngrabPointer)(display, xlib::CurrentTime);
    let message = atom(xlib, display, "_NET_WM_MOVERESIZE");
    send_to_root(xlib, display, xid, message, [
      x as c_long,
      y as c_long,
      action,
      1,
      NET_WM_MOVERESIZE_SOURCE_APPLICATION,
    ]);
  });
}

pub(super) fn toggle_maximized(xid: c_ulong) {
  with_x11((), |xlib, display| unsafe {
    let message = atom(xlib, display, "_NET_WM_STATE");
    let vertical = atom(xlib, display, "_NET_WM_STATE_MAXIMIZED_VERT");
    let horizontal = atom(xlib, display, "_NET_WM_STATE_MAXIMIZED_HORZ");
    send_to_root(xlib, display, xid, message, [
      NET_WM_STATE_TOGGLE,
      vertical as c_long,
      horizontal as c_long,
      1,
      0,
    ]);
  });
}

pub(super) fn show_window_menu(xid: c_ulong, x: c_int, y: c_int) {
  with_x11((), |xlib, display| unsafe {
    (xlib.XUngrabPointer)(display, xlib::CurrentTime);
    let message = atom(xlib, display, "_GTK_SHOW_WINDOW_MENU");
    send_to_root(xlib, display, xid, message, [
      VIRTUAL_CORE_POINTER,
      x as c_long,
      y as c_long,
      0,
      0,
    ]);
  });
}

unsafe fn send_to_root(
  xlib: &xlib::Xlib,
  display: *mut xlib::Display,
  xid: c_ulong,
  message_type: c_ulong,
  data: [c_long; 5],
) {
  unsafe {
    let root = (xlib.XDefaultRootWindow)(display);
    let mut event: xlib::XEvent = std::mem::zeroed();
    event.client_message = xlib::XClientMessageEvent {
      type_: CLIENT_MESSAGE,
      serial: 0,
      send_event: 1,
      display,
      window: xid,
      message_type,
      format: 32,
      data: xlib::ClientMessageData::from(data),
    };
    (xlib.XSendEvent)(
      display,
      root,
      0,
      SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
      &mut event,
    );
  }
}

pub(super) fn set_wm_state(xid: c_ulong, add: bool, atom1: &str, atom2: Option<&str>) {
  with_x11((), |xlib, display| {
    let wm_state = atom(xlib, display, "_NET_WM_STATE");
    let a1 = atom(xlib, display, atom1);
    let a2 = atom2.map(|name| atom(xlib, display, name)).unwrap_or(0);
    let action = if add {
      NET_WM_STATE_ADD
    } else {
      NET_WM_STATE_REMOVE
    };

    unsafe {
      let root = (xlib.XDefaultRootWindow)(display);
      let mut event: xlib::XEvent = std::mem::zeroed();
      event.client_message = xlib::XClientMessageEvent {
        type_: CLIENT_MESSAGE,
        serial: 0,
        send_event: 1,
        display,
        window: xid,
        message_type: wm_state,
        format: 32,
        data: xlib::ClientMessageData::from([action, a1 as c_long, a2 as c_long, 1, 0]),
      };
      (xlib.XSendEvent)(
        display,
        root,
        0,
        SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
        &mut event,
      );
    }
  });
}
