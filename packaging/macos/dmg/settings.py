# The DMG's Finder layout, for dmgbuild (packaging/macos/build.sh passes the app, the background
# and the volume icon): one window, the app on the left, Applications on the right, the brand
# background behind them (background.py draws it and keeps the same positions).
import os.path

app = defines['app']  # noqa: F821 (dmgbuild gives `defines`)
background = defines['background']  # noqa: F821
icon = defines['icon']  # noqa: F821

format = 'ULFO'
files = [app]
symlinks = {'Applications': '/Applications'}
icon_locations = {os.path.basename(app): (180, 200), 'Applications': (480, 200)}
window_rect = ((200, 120), (660, 420))
default_view = 'icon-view'
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
sidebar_width = 0
arrange_by = None
icon_size = 128
text_size = 13
label_pos = 'bottom'
