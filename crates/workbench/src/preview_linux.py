"""WebKitGTK helper. All native calls execute on the process's GTK main thread."""
import ctypes as c
import os
import sys

P, I, S = c.c_void_p, c.c_int, c.c_char_p


def bind(lib, name, result, *args):
    f = getattr(lib, name)
    f.restype, f.argtypes = result, args
    return f


try:
    gtk = c.CDLL("libgtk-3.so.0")
    webkit = c.CDLL("libwebkit2gtk-4.1.so.0")
except OSError:
    sys.exit("Install GTK 3 and WebKitGTK 4.1 to use native preview.")
if not bind(gtk, "gtk_init_check", I, P, P)(None, None):
    sys.exit("GTK could not connect to a display.")

window = bind(gtk, "gtk_window_new", P, I)(0)
bind(gtk, "gtk_window_set_title", None, P, S)(window, b"SIGIL - Web preview")
bind(gtk, "gtk_window_set_default_size", None, P, I, I)(
    window, int(os.environ["SIGIL_PREVIEW_WIDTH"]), int(os.environ["SIGIL_PREVIEW_HEIGHT"]) + 40)
box = bind(gtk, "gtk_box_new", P, I, I)
root, bar = box(1, 0), box(0, 3)
bind(gtk, "gtk_container_add", None, P, P)(window, root)
pack = bind(gtk, "gtk_box_pack_start", None, P, P, I, I, c.c_uint)
pack(root, bar, 0, 0, 0)
context = bind(webkit, "webkit_web_context_new_ephemeral", P)()
view = bind(webkit, "webkit_web_view_new_with_context", P, P)(context)
pack(root, view, 1, 1, 0)
settings = bind(webkit, "webkit_web_view_get_settings", P, P)(view)
bind(webkit, "webkit_settings_set_enable_developer_extras", None, P, I)(settings, 1)
inspector = bind(webkit, "webkit_web_view_get_inspector", P, P)(view)
signal = bind(gtk, "g_signal_connect_data", c.c_ulong, P, S, P, P, P, I)
refs = []


def connect(widget, event, handler):
    # Hold Python callback references until gtk_main returns.
    callback = c.CFUNCTYPE(None, P, P)(lambda _widget, _data: handler())
    refs.append(callback)
    signal(widget, event, callback, None, None, 0)


def button(label, callback):
    control = bind(gtk, "gtk_button_new_with_label", P, S)(label)
    pack(bar, control, 0, 0, 0)
    connect(control, b"clicked", callback)


button(b"Back", lambda: bind(webkit, "webkit_web_view_go_back", None, P)(view))
button(b"Next", lambda: bind(webkit, "webkit_web_view_go_forward", None, P)(view))
button(b"Reload", lambda: bind(webkit, "webkit_web_view_reload", None, P)(view))
entry = bind(gtk, "gtk_entry_new", P)()
pack(bar, entry, 1, 1, 0)
bind(gtk, "gtk_entry_set_text", None, P, S)(entry, os.environ["SIGIL_PREVIEW_URL"].encode())


def navigate():
    url = bind(gtk, "gtk_entry_get_text", S, P)(entry)
    if url.startswith((b"http://", b"https://")):
        bind(webkit, "webkit_web_view_load_uri", None, P, S)(view, url)


connect(entry, b"activate", navigate)
button(b"Go", navigate)
button(b"Inspect", lambda: bind(webkit, "webkit_web_inspector_show", None, P)(inspector))
connect(window, b"destroy", bind(gtk, "gtk_main_quit", None))
bind(gtk, "gtk_widget_show_all", None, P)(window)
navigate()
bind(gtk, "gtk_main", None)()
