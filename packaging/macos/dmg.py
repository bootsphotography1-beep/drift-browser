# Settings of dmgbuild for the disk image. tools/macos-dmg.sh runs it.
# The picture comes from tools/ink.py, which leaves plain paper where the
# icons stand and points its arrow from the first to the second.
app = defines["app"]  # noqa: F821, dmgbuild passes it
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "assets/icons/floe.icns"
format = "UDZO"

# dmgbuild finds dmg@2x.png by itself.
background = "packaging/macos/dmg.png"
default_view = "icon-view"
window_rect = ((200, 180), (660, 400))
icon_size = 112
text_size = 13
icon_locations = {"floe.app": (170, 170), "Applications": (490, 170)}
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
