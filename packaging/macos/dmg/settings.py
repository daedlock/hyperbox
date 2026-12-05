# The DMG's Finder layout, for dmgbuild (packaging/macos/build.sh passes the app, the background
# and the volume icon): one window, the app on the left, Applications on the right, each in a well
# of the brand background (background.py draws it for these positions). The window is 640 x 400
# points of content plus the Finder's 32 pt title bar.
import os.path

app = defines['app']  # noqa: F821 (dmgbuild gives `defines`)
background = defines['background']  # noqa: F821
icon = defines['icon']  # noqa: F821

format = 'ULFO'
files = [app]
symlinks = {'Applications': '/Applications'}
icon_locations = {os.path.basename(app): (176, 200), 'Applications': (464, 200)}
window_rect = ((200, 120), (640, 432))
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
