#!/usr/bin/env python3
import subprocess
import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

try:
    gi.require_version("GtkLayerShell", "0.1")
    from gi.repository import GtkLayerShell
    HAS_LAYER_SHELL = True
except Exception:
    HAS_LAYER_SHELL = False

CSS = b"""
window, .desktop-bg {
    background-color: transparent;
}
.icon-btn {
    background-color: rgba(24, 40, 41, 0.55);
    border: 1px solid rgba(44, 68, 68, 0.85);
    border-radius: 10px;
    padding: 5px 4px;
    color: #FFFFFF;
}
.icon-btn:hover {
    background-color: rgba(44, 68, 68, 0.85);
    border-color: #4DB6AC;
}
.icon-label {
    color: #FFFFFF;
    font-size: 10px;
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.9);
}
"""

DESKTOP_ITEMS = [
    ("Browser", "web-browser", ["/usr/bin/fust-launch", "browser"]),
    ("Files", "system-file-manager", ["/usr/bin/fust-launch", "files"]),
    ("Terminal", "utilities-terminal", ["/usr/bin/fust-launch", "terminal"]),
    ("Editor", "accessories-text-editor", ["/usr/bin/fust-launch", "editor"]),
    ("Settings", "preferences-system", ["/usr/bin/fust-settings"]),
    ("Trash", "user-trash", ["thunar", "trash:///"]),
    ("Bazzite Portal", "system-software-install", ["sh", "-c", "command -v bazzite-portal >/dev/null && exec bazzite-portal || command -v liveinst >/dev/null && exec liveinst || exec anaconda"]),
]


class FustDesktopIcons(Gtk.Window):
    def __init__(self):
        super().__init__(title="Fust Desktop Icons")
        self.set_app_paintable(True)
        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None:
            self.set_visual(visual)

        if HAS_LAYER_SHELL:
            GtkLayerShell.init_for_window(self)
            GtkLayerShell.set_layer(self, GtkLayerShell.Layer.BOTTOM)
            GtkLayerShell.set_anchor(self, GtkLayerShell.Edge.TOP, True)
            GtkLayerShell.set_anchor(self, GtkLayerShell.Edge.LEFT, True)
            GtkLayerShell.set_anchor(self, GtkLayerShell.Edge.BOTTOM, True)
            GtkLayerShell.set_margin(self, GtkLayerShell.Edge.TOP, 38)
            GtkLayerShell.set_margin(self, GtkLayerShell.Edge.BOTTOM, 56)
            GtkLayerShell.set_margin(self, GtkLayerShell.Edge.LEFT, 12)
        else:
            self.set_decorated(False)
            self.move(12, 38)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(screen, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

        # FlowBox wraps icons into a second column automatically on smaller screens (e.g. 800x600)
        flow = Gtk.FlowBox()
        flow.set_orientation(Gtk.Orientation.VERTICAL)
        flow.set_selection_mode(Gtk.SelectionMode.NONE)
        flow.set_row_spacing(6)
        flow.set_column_spacing(8)
        flow.set_homogeneous(True)
        flow.get_style_context().add_class("desktop-bg")
        self.add(flow)

        for label_text, icon_name, cmd in DESKTOP_ITEMS:
            btn = Gtk.Button()
            btn.set_relief(Gtk.ReliefStyle.NONE)
            btn.get_style_context().add_class("icon-btn")
            btn.set_size_request(76, 62)

            inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
            img = Gtk.Image.new_from_icon_name(icon_name, Gtk.IconSize.LARGE_TOOLBAR)
            img.set_pixel_size(28)
            lbl = Gtk.Label(label=label_text)
            lbl.get_style_context().add_class("icon-label")
            inner.pack_start(img, False, False, 0)
            inner.pack_start(lbl, False, False, 0)
            btn.add(inner)
            btn.connect("clicked", lambda _b, c=cmd: subprocess.Popen(c, start_new_session=True))
            flow.add(btn)

        self.show_all()


if __name__ == "__main__":
    win = FustDesktopIcons()
    win.connect("destroy", Gtk.main_quit)
    Gtk.main()
