#!/usr/bin/env python3
import os
import shutil
import subprocess
import threading
import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GLib

CSS = b"""
window {
    background-color: #182829;
    color: #FFFFFF;
}
.sidebar {
    background-color: #0E1718;
    border-right: 1px solid #2C4444;
}
.nav-btn {
    background: transparent;
    color: #A0B2B2;
    border-radius: 8px;
    padding: 8px 12px;
}
.nav-btn:hover {
    background-color: #2C4444;
    color: #FFFFFF;
}
.nav-btn.active {
    background-color: #2C4444;
    color: #4DB6AC;
    font-weight: bold;
}
.card {
    background-color: #0E1718;
    border: 1px solid #2C4444;
    border-radius: 12px;
    padding: 14px;
}
.title-h1 {
    font-size: 16px;
    font-weight: bold;
    color: #FFFFFF;
}
.muted {
    color: #A0B2B2;
    font-size: 12px;
}
.accent-btn {
    background-color: #4DB6AC;
    color: #0E1718;
    font-weight: bold;
    border-radius: 8px;
    padding: 7px 14px;
}
progressbar trough {
    background-color: #182829;
    border-radius: 6px;
    min-height: 8px;
}
progressbar progress {
    background-color: #4DB6AC;
    border-radius: 6px;
    min-height: 8px;
}
"""


def run_cmd(cmd):
    try:
        return subprocess.check_output(cmd, shell=True, stderr=subprocess.STDOUT, text=True).strip()
    except Exception as e:
        return str(e)


def read_mem_human():
    info = {}
    with open("/proc/meminfo") as f:
        for line in f:
            parts = line.split()
            if len(parts) >= 2:
                info[parts[0].rstrip(":")] = int(parts[1])
    total_gb = info.get("MemTotal", 1) / (1024 * 1024)
    avail_gb = info.get("MemAvailable", 0) / (1024 * 1024)
    used_gb = max(0.0, total_gb - avail_gb)
    pct = (used_gb / total_gb) if total_gb > 0 else 0.0
    return used_gb, total_gb, pct


class FustControlCenter(Gtk.Window):
    def __init__(self):
        super().__init__(title="Fust OS — System Control Center")
        self.set_wmclass("fust-control-center", "fust-control-center")
        self.set_default_size(840, 540)
        self.set_position(Gtk.WindowPosition.CENTER)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            self.get_screen(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        root = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        self.add(root)

        # Left Sidebar
        sidebar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        sidebar.set_size_request(210, -1)
        sidebar.get_style_context().add_class("sidebar")
        sidebar.set_margin_top(10)
        sidebar.set_margin_bottom(10)
        sidebar.set_margin_start(10)
        sidebar.set_margin_end(10)
        root.pack_start(sidebar, False, False, 0)

        header = Gtk.Label(label="Fust OS Settings", xalign=0)
        header.get_style_context().add_class("title-h1")
        header.set_margin_bottom(8)
        sidebar.pack_start(header, False, False, 0)

        self.stack = Gtk.Stack()
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack.set_margin_top(16)
        self.stack.set_margin_bottom(16)
        self.stack.set_margin_start(20)
        self.stack.set_margin_end(20)
        root.pack_start(self.stack, True, True, 0)

        self.nav_buttons = {}
        pages = [
            ("overview", "Overview & Performance", self.build_overview),
            ("apps", "Default Apps", self.build_apps),
            ("display", "Display", self.build_display),
            ("network", "Network & Wi-Fi", self.build_network),
            ("sound", "Sound (PipeWire)", self.build_sound),
            ("bluetooth", "Bluetooth", self.build_bluetooth),
            ("power", "Power & Battery", self.build_power),
            ("keyboard", "Keyboard & Language", self.build_locale),
            ("datetime", "Date & Time", self.build_datetime),
            ("personalization", "Personalization", self.build_personalization),
            ("update", "System Update", self.build_update),
        ]

        for pid, label_text, builder in pages:
            self.stack.add_named(builder(), pid)
            btn = Gtk.Button(label=label_text)
            btn.set_relief(Gtk.ReliefStyle.NONE)
            btn.get_style_context().add_class("nav-btn")
            btn.get_child().set_xalign(0)
            btn.connect("clicked", lambda _b, p=pid: self.select_page(p))
            sidebar.pack_start(btn, False, False, 0)
            self.nav_buttons[pid] = btn

        self.select_page("overview")
        GLib.timeout_add(1500, self.refresh_telemetry)
        self.show_all()

    def select_page(self, pid):
        self.stack.set_visible_child_name(pid)
        for k, b in self.nav_buttons.items():
            ctx = b.get_style_context()
            if k == pid:
                ctx.add_class("active")
            else:
                ctx.remove_class("active")

    def make_card(self, title_text):
        card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        card.get_style_context().add_class("card")
        lbl = Gtk.Label(label=title_text, xalign=0)
        lbl.get_style_context().add_class("title-h1")
        card.pack_start(lbl, False, False, 0)
        return card

    def build_overview(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        sys_card = self.make_card("System Overview (Bazzite / Fedora Atomic)")
        os_name = run_cmd("grep -m1 'PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '\"'")
        kernel = run_cmd("uname -srm")
        cpu_model = run_cmd("grep -m1 'model name' /proc/cpuinfo | cut -d: -f2").strip()
        disk = shutil.disk_usage("/")
        disk_used = disk.used / (1024**3)
        disk_tot = disk.total / (1024**3)
        atomic_info = run_cmd("bootc status --booted 2>/dev/null | head -n 4 || rpm-ostree status --booted 2>/dev/null | head -n 4 || echo 'Immutable /usr (Bazzite)'")

        if os_name:
            sys_card.pack_start(Gtk.Label(label=f"OS: {os_name}", xalign=0), False, False, 0)
        sys_card.pack_start(Gtk.Label(label=f"Kernel: {kernel}", xalign=0), False, False, 0)
        sys_card.pack_start(Gtk.Label(label=f"CPU: {cpu_model}", xalign=0), False, False, 0)
        sys_card.pack_start(Gtk.Label(label=f"Disk (/): {disk_used:.1f} GB / {disk_tot:.1f} GB", xalign=0), False, False, 0)
        atomic_lbl = Gtk.Label(label=atomic_info, xalign=0)
        atomic_lbl.set_line_wrap(True)
        sys_card.pack_start(atomic_lbl, False, False, 0)
        box.pack_start(sys_card, False, False, 0)

        perf_card = self.make_card("Live Memory & Load")
        self.ram_lbl = Gtk.Label(xalign=0)
        self.ram_bar = Gtk.ProgressBar()
        self.load_lbl = Gtk.Label(xalign=0)
        perf_card.pack_start(self.ram_lbl, False, False, 0)
        perf_card.pack_start(self.ram_bar, False, False, 0)
        perf_card.pack_start(self.load_lbl, False, False, 0)
        box.pack_start(perf_card, False, False, 0)
        self.refresh_telemetry()
        return box

    def refresh_telemetry(self):
        used, total, pct = read_mem_human()
        load = run_cmd("cut -d' ' -f1-3 /proc/loadavg")
        self.ram_lbl.set_text(f"RAM: {used:.2f} GB / {total:.2f} GB ({pct*100:.0f}%)")
        self.ram_bar.set_fraction(min(1.0, max(0.0, pct)))
        self.load_lbl.set_text(f"Load Average: {load}")
        return True

    def build_display(self):
        card = self.make_card("Display (Wayland / Sway)")
        out = Gtk.Label(label=run_cmd("wlr-randr 2>/dev/null || swaymsg -t get_outputs 2>/dev/null | head -n 14"), xalign=0)
        out.set_line_wrap(True)
        card.pack_start(out, False, False, 0)
        return card

    def build_network(self):
        card = self.make_card("Network & Wi-Fi (NetworkManager)")
        status = Gtk.Label(label=run_cmd("nmcli -f DEVICE,TYPE,STATE,CONNECTION dev status"), xalign=0)
        status.set_line_wrap(True)
        btn = Gtk.Button(label="Scan Wi-Fi Networks")
        btn.get_style_context().add_class("accent-btn")
        wifi_lbl = Gtk.Label(label="", xalign=0)
        wifi_lbl.set_line_wrap(True)
        btn.connect("clicked", lambda _b: wifi_lbl.set_text(run_cmd("nmcli -f SSID,SIGNAL,SECURITY dev wifi list | head -n 8")))
        card.pack_start(status, False, False, 0)
        card.pack_start(btn, False, False, 0)
        card.pack_start(wifi_lbl, False, False, 0)
        return card

    def build_sound(self):
        card = self.make_card("Sound (PipeWire / wpctl)")
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 5)
        scale.set_value(75)
        scale.connect("value-changed", lambda s: subprocess.Popen(["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", f"{int(s.get_value())}%"]))
        mute_btn = Gtk.Button(label="Toggle Mute")
        mute_btn.connect("clicked", lambda _b: subprocess.Popen(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]))
        card.pack_start(Gtk.Label(label="Master Volume:", xalign=0), False, False, 0)
        card.pack_start(scale, False, False, 0)
        card.pack_start(mute_btn, False, False, 0)
        return card

    def build_bluetooth(self):
        card = self.make_card("Bluetooth (BlueZ)")
        lbl = Gtk.Label(label=run_cmd("bluetoothctl show | head -n 8"), xalign=0)
        lbl.set_line_wrap(True)
        card.pack_start(lbl, False, False, 0)
        return card

    def build_apps(self):
        card = self.make_card("Default Applications (xdg-mime)")
        browser = run_cmd("xdg-mime query default x-scheme-handler/https 2>/dev/null || echo 'firefox.desktop'")
        files = run_cmd("xdg-mime query default inode/directory 2>/dev/null || echo 'thunar.desktop'")
        editor = run_cmd("xdg-mime query default text/plain 2>/dev/null || echo 'fust-edit.desktop'")
        card.pack_start(Gtk.Label(label=f"Web Browser: {browser}", xalign=0), False, False, 0)
        card.pack_start(Gtk.Label(label=f"File Manager: {files}", xalign=0), False, False, 0)
        card.pack_start(Gtk.Label(label=f"Text Editor: {editor}", xalign=0), False, False, 0)
        return card

    def build_power(self):
        card = self.make_card("Power & Session (systemd-logind / UPower)")
        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        for text, cmd in [
            ("Lock", ["/usr/bin/fust-shell", "lock"]),
            ("Suspend", ["systemctl", "suspend"]),
            ("Reboot", ["systemctl", "reboot"]),
            ("Shutdown", ["systemctl", "poweroff"]),
        ]:
            b = Gtk.Button(label=text)
            b.connect("clicked", lambda _b, c=cmd: subprocess.Popen(c))
            row.pack_start(b, False, False, 0)
        card.pack_start(row, False, False, 0)
        return card

    def build_locale(self):
        card = self.make_card("Language & Keyboard (localectl)")
        th_btn = Gtk.Button(label="Set Thai (th_TH.UTF-8 · ICT +7)")
        th_btn.get_style_context().add_class("accent-btn")
        th_btn.connect("clicked", lambda _b: subprocess.Popen(["/usr/bin/fust-settings", "language", "th"]))
        en_btn = Gtk.Button(label="Set English (en_US.UTF-8)")
        en_btn.connect("clicked", lambda _b: subprocess.Popen(["/usr/bin/fust-settings", "language", "en"]))
        card.pack_start(th_btn, False, False, 0)
        card.pack_start(en_btn, False, False, 0)
        return card

    def build_datetime(self):
        card = self.make_card("Date & Time (timedatectl)")
        lbl = Gtk.Label(label=run_cmd("timedatectl status"), xalign=0)
        lbl.set_line_wrap(True)
        ntp_btn = Gtk.Button(label="Enable NTP Sync & Asia/Bangkok")
        ntp_btn.connect("clicked", lambda _b: (subprocess.run(["sudo", "timedatectl", "set-timezone", "Asia/Bangkok"]), lbl.set_text(run_cmd("timedatectl status"))))
        card.pack_start(lbl, False, False, 0)
        card.pack_start(ntp_btn, False, False, 0)
        return card

    def build_personalization(self):
        card = self.make_card("Personalization (Fust Dark Teal Theme)")
        lbl = Gtk.Label(label=run_cmd("cat /etc/fust-os/theme.conf 2>/dev/null || echo 'THEME=dark-teal\nACCENT=#4DB6AC'"), xalign=0)
        card.pack_start(lbl, False, False, 0)
        return card

    def build_update(self):
        card = self.make_card("Unified System Updater (bootc / rpm-ostree + Flatpak + ujust)")
        log_lbl = Gtk.Label(label="Click 'Update System' to update Bazzite OS, Flatpak apps, and ujust recipes.", xalign=0)
        log_lbl.set_line_wrap(True)
        btn_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        check_btn = Gtk.Button(label="Check Updates")
        btn = Gtk.Button(label="Update System")
        btn.get_style_context().add_class("accent-btn")

        def run_updater(cmd, status_msg):
            btn.set_sensitive(False)
            check_btn.set_sensitive(False)
            log_lbl.set_text(status_msg)
            def worker():
                out = run_cmd(cmd)
                GLib.idle_add(lambda: (log_lbl.set_text(out[-800:]), btn.set_sensitive(True), check_btn.set_sensitive(True)))
            threading.Thread(target=worker, daemon=True).start()

        check_btn.connect("clicked", lambda _b: run_updater("/usr/bin/fust-update --check", "Checking Bazzite / Flatpak updates..."))
        btn.connect("clicked", lambda _b: run_updater("/usr/bin/fust-update", "Running fust-update (bootc / rpm-ostree + flatpak + ujust)..."))
        btn_row.pack_start(check_btn, False, False, 0)
        btn_row.pack_start(btn, False, False, 0)
        card.pack_start(btn_row, False, False, 0)
        card.pack_start(log_lbl, False, False, 0)
        return card


if __name__ == "__main__":
    win = FustControlCenter()
    win.connect("destroy", Gtk.main_quit)
    Gtk.main()
