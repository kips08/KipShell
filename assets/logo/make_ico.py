import sys
from PIL import Image, ImageDraw
N = 1024; k = N / 140
im = Image.new("RGBA", (N, N), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
d.rounded_rectangle([0, 0, N - 1, N - 1], radius=34 * k, fill="#1e293b")
d.rounded_rectangle([34.5 * k, 26 * k, 52.5 * k, 114 * k], radius=9 * k, fill="#ffffff")
moon = Image.new("L", (N, N), 0)
m = ImageDraw.Draw(moon)
m.ellipse([(86.5 - 36) * k, (70 - 36) * k, (86.5 + 36) * k, (70 + 36) * k], fill=255)
m.ellipse([(109.5 - 31) * k, (70 - 31) * k, (109.5 + 31) * k, (70 + 31) * k], fill=0)
im.paste(Image.new("RGBA", (N, N), "#fde68a"), (0, 0), moon)
big = im.resize((256, 256), Image.Resampling.LANCZOS)
sizes = [(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 256)]
big.save(sys.argv[1], sizes=sizes)
big.resize((64, 64), Image.Resampling.LANCZOS).save(sys.argv[2])
