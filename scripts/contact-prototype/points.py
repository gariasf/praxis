"""Mean display value over a box at each of room B's points, as the contact trigger's reading of house named them:
points.py <png>... (house frame 1320 at 2560x1440)."""
import subprocess
import sys

POINTS = {
    "under ball": (780, 884),
    "left of ball's foot": (700, 905),
    "open boards": (1000, 940),
    "crate's foot": (2160, 1172),
}


def box_mean(path, x, y, half=4):
    geometry = f"{2 * half + 1}x{2 * half + 1}+{x - half}+{y - half}"
    output = subprocess.run(
        ["magick", path, "-alpha", "off", "-crop", geometry, "+repage", "-colorspace", "Gray", "-format", "%[fx:mean*255]", "info:"],
        capture_output=True, text=True, check=True,
    ).stdout
    return float(output)


for path in sys.argv[1:]:
    values = {name: box_mean(path, *point) for name, point in POINTS.items()}
    open_boards = values["open boards"]
    cells = "  ".join(f"{name} {value:5.1f}" for name, value in values.items())
    print(f"{path.rsplit('/', 1)[-1]:32} {cells}  under/open {values['under ball'] / open_boards:.3f}")
