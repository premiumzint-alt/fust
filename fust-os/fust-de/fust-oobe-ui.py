#!/usr/bin/env python3
import subprocess
import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

CSS = b"""
window {
    background-color: #182829;
    color: #FFFFFF;
}
.title-lbl {
    font-size: 20px;
    font-weight: bold;
    color: #FFFFFF;
}
.sub-lbl {
    font-size: 12px;
    color: #A0B2B2;
}
.card {
    background-color: #0E1718;
    border: 1px solid #2C4444;
    border-radius: 12px;
    padding: 14px;
}
button.primary {
    background-color: #4DB6AC;
    color: #0E1718;
    font-weight: bold;
    border-radius: 10px;
    padding: 8px 18px;
}
"""


class FustOOBE(Gtk.Window):
    def __init__(self):
        super().__init__(title="Welcome to Fust Linux OS")
        self.set_wmclass("fust-oobe-ui", "fust-oobe-ui")
        self.set_default_size(520, 420)
        self.set_position(Gtk.WindowPosition.CENTER)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            self.get_screen(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16)
        root.set_margin_top(24)
        root.set_margin_bottom(24)
        root.set_margin_start(28)
        root.set_margin_end(28)
        self.add(root)

        title = Gtk.Label(label="Welcome to Fust Linux OS")
        title.get_style_context().add_class("title-lbl")
        title.set_xalign(0)
        sub = Gtk.Label(label="First-Boot Setup — Language, Keyboard, Timezone & Network")
        sub.get_style_context().add_class("sub-lbl")
        sub.set_xalign(0)
        root.pack_start(title, False, False, 0)
        root.pack_start(sub, False, False, 0)

        card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        card.get_style_context().add_class("card")
        root.pack_start(card, True, True, 0)

        card.pack_start(Gtk.Label(label="Language & Region:", xalign=0), False, False, 0)
        self.lang_combo = Gtk.ComboBoxText()
        self.lang_combo.append("th", "Thai (th_TH.UTF-8 · Asia/Bangkok ICT +7)")
        self.lang_combo.append("en", "English (en_US.UTF-8)")
        self.lang_combo.set_active(0)
        card.pack_start(self.lang_combo, False, False, 0)

        card.pack_start(Gtk.Label(label="Keyboard Layout:", xalign=0), False, False, 0)
        self.kb_combo = Gtk.ComboBoxText()
        self.kb_combo.append("th,us", "Thai + US English (Alt+Shift)")
        self.kb_combo.append("us", "US English")
        self.kb_combo.set_active(0)
        card.pack_start(self.kb_combo, False, False, 0)

        self.wifi_btn = Gtk.Button(label="Enable Wi-Fi & Scan Networks (nmcli)")
        self.wifi_btn.connect("clicked", self.scan_wifi)
        card.pack_start(self.wifi_btn, False, False, 0)
        self.status_lbl = Gtk.Label(label="Ready to configure your Fust OS desktop.", xalign=0)
        self.status_lbl.get_style_context().add_class("sub-lbl")
        card.pack_start(self.status_lbl, False, False, 0)

        actions = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        portal_btn = Gtk.Button(label="Open Bazzite Portal")
        portal_btn.connect("clicked", self.open_portal)
        actions.pack_start(portal_btn, False, False, 0)

        finish_btn = Gtk.Button(label="Apply & Start Fust OS")
        finish_btn.get_style_context().add_class("primary")
        finish_btn.connect("clicked", self.apply_and_finish)
        actions.pack_end(finish_btn, False, False, 0)
        root.pack_end(actions, False, False, 0)
        self.show_all()

    def open_portal(self, _btn):
        subprocess.Popen(
            ["sh", "-c", "command -v bazzite-portal >/dev/null && exec bazzite-portal || command -v liveinst >/dev/null && exec liveinst || exec ujust-picker"],
            start_new_session=True,
        )

    def scan_wifi(self, _btn):
        subprocess.run(["nmcli", "radio", "wifi", "on"], check=False)
        out = subprocess.getoutput("nmcli -t -f SSID,SIGNAL dev wifi list | head -n 4")
        self.status_lbl.set_text(out if out else "No Wi-Fi networks detected (Ethernet active).")

    def apply_and_finish(self, _btn):
        lang = self.lang_combo.get_active_id() or "th"
        kb = self.kb_combo.get_active_id() or "th,us"
        if lang == "th":
            subprocess.run(["sudo", "localectl", "set-locale", "LANG=th_TH.UTF-8"], check=False)
            subprocess.run(["sudo", "timedatectl", "set-timezone", "Asia/Bangkok"], check=False)
        else:
            subprocess.run(["sudo", "localectl", "set-locale", "LANG=en_US.UTF-8"], check=False)
        subprocess.run(["sudo", "timedatectl", "set-ntp", "true"], check=False)
        subprocess.run(["sudo", "localectl", "set-x11-keymap", kb, "", "", "grp:alt_shift_toggle"], check=False)
        subprocess.run(["sudo", "mkdir", "-p", "/etc/fust-os"], check=False)
        subprocess.run(["sudo", "touch", "/etc/fust-os/.oobe-done"], check=False)
        Gtk.main_quit()


if __name__ == "__main__":
    win = FustOOBE()
    win.connect("destroy", Gtk.main_quit)
    Gtk.main()
