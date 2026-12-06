"""The DMG volume icon's drive, as a 3D model rendered with Cycles. Run on a machine with Blender 4.2
or later, and python3 with numpy and Pillow (build.py makes the colours):

    blender -b --factory-startup -P crates/desktop/data/icons/macos/volume/render.py

It writes, next to itself, drive.blend (the scene) and drive.png (1024 x 1024, transparent, without the
brand box: build.py puts the box on the face and makes hyperbox-volume.icns from it).

The drive is a tall slab whose outline has continuous corners. Its front edge turns away like a
cylinder on the left and right sides (a wide bevel) and with a narrow bevel on the top and bottom, as
Apple's drive icons do. The bay is a capsule in front of the slab's lower end, as on Apple's drives: its
round ends follow the slab's bottom corners, so the two share the left, right and bottom edges, and the
slab shows only in the corners above the capsule's ends. A thin dark gasket lies between them. The
camera is orthographic and straight at the front; 1 unit is 100 px at 1024. The flat face shows the
albedo exactly: the script measures what the lights give a flat face and corrects the albedo for it.
corrects the albedo for it."""
import math
import pathlib
import subprocess
import tempfile

import bmesh
import bpy
import mathutils
import numpy as np

HERE = pathlib.Path(__file__).resolve().parent
PX = 1024

# The silhouette in canvas px (the footprint of Apple's drives) and the top of the bay.
X0, X1, Y0, Y1, BAY = 152, 872, 74, 950, 842
W, H = (X1 - X0) / 100, (Y1 - Y0) / 100
TOP = 2.1  # the slab's top corners: how far they turn over (units, a superellipse of exponent 4)
ENDS = (Y1 - BAY) / 200, 2.0  # the bay's round ends: half circles, as on Apple's drives
SIDE_BEVEL, EDGE_BEVEL = 0.62, 0.12  # the slab's bevel on the left and right sides, top and bottom
BAY_BEVEL, BAY_EDGE = 0.10, 0.05
DEPTH, PROUD, GASKET = 1.36, 0.10, 0.025  # the slab's depth, how far the bay stands out, the gasket
ROUGHNESS, METALLIC, COAT = 0.36, 1.0, 0.0
BAY_ROUGHNESS = 0.5
LED = (786, 896, 0.19, 0.125)  # centre (px), half width and half height (units)
SAMPLES, RENDER = 1024, 2048


def z_of(py):
    return (PX / 2 - py) / 100


def outline(top, bottom, corners_top, corners_bottom, side, edge, n=48):
    """A rounded rectangle from x X0..X1 and z top..bottom with superellipse corners (radius,
    exponent), counterclockwise seen from the front, with each point's outward normal and bevel: `side`
    on the left and right, `edge` on the top and bottom."""
    hw = W / 2
    t = np.linspace(0, math.pi / 2, n, endpoint=False)
    pts = []
    (rt, et), (rb, eb) = corners_top, corners_bottom
    # (corner centre, radius, exponent, start angle): bottom right, top right, top left, bottom left.
    for cx, cz, r, e, a0 in ((hw - rb, bottom + rb, rb, eb, -math.pi / 2), (hw - rt, top - rt, rt, et, 0),
                             (-hw + rt, top - rt, rt, et, math.pi / 2), (-hw + rb, bottom + rb, rb, eb, math.pi)):
        c, s = np.cos(a0 + t), np.sin(a0 + t)
        pts += list(zip(cx + r * np.sign(c) * np.abs(c) ** (2 / e), cz + r * np.sign(s) * np.abs(s) ** (2 / e)))
    p = np.array(pts)
    tangent = np.roll(p, -1, 0) - np.roll(p, 1, 0)
    normal = np.stack([tangent[:, 1], -tangent[:, 0]], 1)
    normal /= np.linalg.norm(normal, axis=1)[:, None]
    return p, normal, edge + (side - edge) * np.abs(normal[:, 0]) ** 3


def slab(name, shape, front, depth, k=16):
    """A slab from an outline: front cap, front bevel (quarter ellipse rings), side wall, back bevel,
    back cap. The normals are set from the analytic surface, so the flat caps stay flat."""
    p, n, b = shape
    phis = np.linspace(0, math.pi / 2, k + 1)
    rings, normals = [], []
    for side in (-1, 1):  # the front rings, then the back rings (reversed: from the wall to the cap)
        for phi in (phis if side < 0 else phis[::-1]):
            xz = p - (b * (1 - math.sin(phi)))[:, None] * n
            y = front + depth / 2 + side * (depth / 2 - b * (1 - math.cos(phi)))
            rings.append(np.column_stack([xz[:, 0], y, xz[:, 1]]))
            nn = np.column_stack([math.sin(phi) * n[:, 0], np.full(len(p), side * math.cos(phi)), math.sin(phi) * n[:, 1]])
            normals.append(nn / np.linalg.norm(nn, axis=1)[:, None])
    verts = np.concatenate(rings)
    m = len(p)
    faces = []
    for r in range(len(rings) - 1):
        a, c = r * m, (r + 1) * m
        faces += [(a + i, a + (i + 1) % m, c + (i + 1) % m, c + i) for i in range(m)]
    last = (len(rings) - 1) * m
    faces += [tuple(range(m)), tuple(range(last, last + m))]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts.tolist(), [], faces)
    mesh.validate()
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)  # all outward
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = True
    mesh.normals_split_custom_set_from_vertices(np.concatenate(normals).tolist())
    # UVs: the front projection over the silhouette's box (the albedo's layout).
    uv = mesh.uv_layers.new(name='front')
    co = verts[np.array([l.vertex_index for l in mesh.loops])]
    uv.data.foreach_set('uv', np.column_stack([(co[:, 0] + W / 2) / W, (co[:, 2] - z_of(Y1)) / H]).ravel())
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def gasket_outline():
    """The bay's outline 2.5 px larger round its top and the upper half of its ends (the dark joint);
    on the lower half it stays on the bay's outline, so it never shows past the silhouette."""
    p, n, _ = outline(z_of(BAY), z_of(Y1), ENDS, ENDS, 0, 0)
    q = p + (GASKET * (n[:, 1] * 3).clip(0, 1))[:, None] * n
    q[:, 0] = q[:, 0].clip(-W / 2, W / 2)
    return q, n, np.full(len(q), 0.005)


def albedo_images(scale=8):
    """build.py's face and bay colours over the silhouette's box, as linear float images (the scene
    corrects them later)."""
    w, h, bay = (X1 - X0) // scale, (Y1 - Y0) // scale, (BAY - Y0) // scale
    with tempfile.TemporaryDirectory() as scratch:
        out = pathlib.Path(scratch) / 'albedo.npy'
        code = f'import build, numpy; numpy.save({str(out)!r}, build.volume_albedo({w}, {h}, {bay}))'
        subprocess.run(['python3', '-c', code], cwd=HERE.parent, check=True)
        srgb = np.load(out)
    linear = np.where(srgb <= 0.04045, srgb / 12.92, ((srgb + 0.055) / 1.055) ** 2.4)[:, ::-1]  # rows go up
    images = []
    for name in ('face', 'bay'):
        image = bpy.data.images.new(name, w, h, alpha=False, float_buffer=True)
        image.colorspace_settings.name = 'Linear Rec.709'
        images.append(image)
    return images, linear


def set_pixels(image, rgb):
    rgba = np.concatenate([rgb, np.ones(rgb.shape[:2] + (1,))], 2).astype(np.float32)
    image.pixels.foreach_set(rgba.ravel())
    image.update()
    image.pack()


def node(tree, kind, **values):
    """A new node; each value sets a node property (operation, data_type) or an input."""
    n = tree.nodes.new(kind)
    for key, value in values.items():
        if key in n.inputs:
            n.inputs[key].default_value = value
        else:
            setattr(n, key, value)
    return n


def metal(name, image, roughness, coat=0.0):
    """Anodized metal (the colour is in its reflection) with the albedo by front projection."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Metallic'].default_value = METALLIC
    bsdf.inputs['Roughness'].default_value = roughness
    bsdf.inputs['Coat Weight'].default_value = coat
    bsdf.inputs['Coat Roughness'].default_value = 0.12
    tex = mat.node_tree.nodes.new('ShaderNodeTexImage')
    tex.image, tex.interpolation, tex.extension = image, 'Cubic', 'EXTEND'
    mat.node_tree.links.new(tex.outputs['Color'], bsdf.inputs['Base Color'])
    return mat


def plain(name, colour, roughness, metallic=0.0, coat=0.0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Base Color'].default_value = colour + (1,)
    bsdf.inputs['Roughness'].default_value = roughness
    bsdf.inputs['Metallic'].default_value = metallic
    bsdf.inputs['Coat Weight'].default_value = coat
    return mat


def sun(name, toward, strength, angle, lights):
    """A sun from the direction `toward` (from the drive to the light) that lights only the collection
    `lights`. Parallel light gives every point of the flat face the same light."""
    data = bpy.data.lights.new(name, 'SUN')
    data.energy, data.angle = strength, math.radians(angle)
    obj = bpy.data.objects.new(name, data)
    obj.rotation_euler = mathutils.Vector(toward).to_track_quat('Z', 'Y').to_euler()
    obj.light_linking.receiver_collection = bpy.data.collections[lights]
    bpy.context.scene.collection.objects.link(obj)
    return obj


# The dome's light by the angle from the camera (degrees): the reflection that each point of a side
# turns to, from the flat face (0) to the rim (180).
STUDIO = ((0, 1.0), (18, 1.0), (32, 1.25), (44, 1.7), (56, 1.3), (70, 0.75), (90, 0.45), (106, 0.42),
          (126, 0.8), (146, 1.2), (180, 1.4))
KEY = (-0.5, -0.4, 0.75)
SKY = 0.45


def dome(s):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96, ring_count=48, radius=40)
    obj = bpy.context.object
    obj.name = 'studio'
    # Only glossy rays see it: the metal reflects it, and the shadow catcher, which counts all diffuse
    # light in its reference, does not (a grey haze over the whole canvas).
    obj.visible_camera = obj.visible_shadow = obj.visible_diffuse = False
    mat = bpy.data.materials.new('studio')
    mat.cycles.emission_sampling = 'NONE'
    mat.use_nodes = True
    t = mat.node_tree
    t.nodes.clear()
    coord = t.nodes.new('ShaderNodeTexCoord')
    direction = node(t, 'ShaderNodeVectorMath', operation='NORMALIZE')
    t.links.new(coord.outputs['Object'], direction.inputs[0])
    xyz = t.nodes.new('ShaderNodeSeparateXYZ')
    t.links.new(direction.outputs[0], xyz.inputs[0])
    angle = node(t, 'ShaderNodeMath', operation='ARCCOSINE')
    toward = node(t, 'ShaderNodeMath', operation='MULTIPLY')
    toward.inputs[1].default_value = -1
    t.links.new(xyz.outputs['Y'], toward.inputs[0])
    t.links.new(toward.outputs[0], angle.inputs[0])
    curve = node(t, 'ShaderNodeMapRange', interpolation_type='LINEAR')
    curve.inputs['From Min'].default_value, curve.inputs['From Max'].default_value = 0, math.pi
    t.links.new(angle.outputs[0], curve.inputs['Value'])
    ramp = t.nodes.new('ShaderNodeValToRGB')
    stops = ramp.color_ramp.elements
    for i, (deg, value) in enumerate(STUDIO):
        stop = stops[i] if i < 2 else stops.new(deg / 180)
        stop.position, stop.color = deg / 180, (value, value, value, 1)
    t.links.new(curve.outputs['Result'], ramp.inputs['Fac'])
    key = node(t, 'ShaderNodeVectorMath', operation='DOT_PRODUCT')
    key.inputs[1].default_value = mathutils.Vector(KEY).normalized()
    t.links.new(direction.outputs[0], key.inputs[0])
    lift = node(t, 'ShaderNodeMath', operation='MULTIPLY_ADD')
    lift.inputs[1].default_value, lift.inputs[2].default_value = 0.08, 1
    t.links.new(key.outputs['Value'], lift.inputs[0])
    # The sky: light from above, which only the top edge turns to.
    up = node(t, 'ShaderNodeMath', operation='MAXIMUM')
    t.links.new(xyz.outputs['Z'], up.inputs[0])
    up.inputs[1].default_value = 0
    sky = node(t, 'ShaderNodeMath', operation='POWER')
    t.links.new(up.outputs[0], sky.inputs[0])
    sky.inputs[1].default_value = 3
    lit = node(t, 'ShaderNodeMath', operation='MULTIPLY_ADD')
    t.links.new(sky.outputs[0], lit.inputs[0])
    lit.inputs[1].default_value = SKY
    t.links.new(ramp.outputs['Color'], lit.inputs[2])
    light = node(t, 'ShaderNodeVectorMath', operation='SCALE')
    t.links.new(lit.outputs[0], light.inputs[0])
    t.links.new(lift.outputs[0], light.inputs['Scale'])
    emission = node(t, 'ShaderNodeEmission', Strength=1.0)
    t.links.new(light.outputs[0], emission.inputs['Color'])
    out = t.nodes.new('ShaderNodeOutputMaterial')
    t.links.new(emission.outputs[0], out.inputs['Surface'])
    obj.data.materials.append(mat)
    obj.light_linking.receiver_collection = bpy.data.collections['drive']
    return obj


def scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.engine = 'CYCLES'
    prefs = bpy.context.preferences.addons['cycles'].preferences
    for kind in ('OPTIX', 'CUDA', 'METAL', 'HIP', 'ONEAPI'):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            if any(d.type == kind for d in prefs.devices):
                for d in prefs.devices:
                    d.use = d.type == kind
                s.cycles.device = 'GPU'
                break
        except TypeError:
            continue
    s.cycles.use_denoising = False
    s.cycles.max_bounces = 8
    s.cycles.diffuse_bounces = 0  # the wall takes only direct light: no haze of bounced light on it
    s.render.film_transparent = True
    s.view_settings.view_transform = 'Standard'
    s.view_settings.look = 'None'
    s.view_settings.exposure, s.view_settings.gamma = 0, 1
    s.display_settings.display_device = 'sRGB'
    s.render.resolution_x = s.render.resolution_y = RENDER

    cam = bpy.data.objects.new('camera', bpy.data.cameras.new('camera'))
    cam.data.type, cam.data.ortho_scale = 'ORTHO', PX / 100
    cam.location, cam.rotation_euler = (0, -40, 0), (math.pi / 2, 0, 0)
    cam.data.clip_end = 100
    s.collection.objects.link(cam)
    s.camera = cam

    (face_image, bay_image), linear = albedo_images()
    front = -DEPTH / 2
    body = slab('body', outline(z_of(Y0), z_of(Y1), (TOP, 4), ENDS, SIDE_BEVEL, EDGE_BEVEL), front, DEPTH)
    body.data.materials.append(metal('face', face_image, ROUGHNESS, COAT))
    bay = slab('bay', outline(z_of(BAY), z_of(Y1), ENDS, ENDS, BAY_BEVEL, BAY_EDGE), front - PROUD, PROUD + 0.4)
    bay.data.materials.append(metal('bay', bay_image, BAY_ROUGHNESS))
    gasket = slab('gasket', gasket_outline(), front - 0.004, 0.2, k=4)
    gasket.data.materials.append(plain('gasket', (0.03, 0.03, 0.035), 0.6))

    # The LED: a flattened dome set into the bay's front.
    bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1)
    led = bpy.context.object
    led.name = 'led'
    lx, ly, rx, rz = LED
    led.location = ((lx - PX / 2) / 100, front - PROUD + 0.01, z_of(ly))
    led.scale = (rx, 0.045, rz)
    bpy.ops.object.shade_smooth()
    led.data.materials.append(plain('led', (0.92, 0.92, 0.93), 0.18, coat=0.6))

    # The wall behind catches the drive's shadow; nothing else sees it.
    bpy.ops.mesh.primitive_plane_add(size=40, location=(0, DEPTH / 2 + 0.06, 0), rotation=(math.pi / 2, 0, 0))
    wall = bpy.context.object
    wall.name = 'backdrop'
    wall.is_shadow_catcher = True
    wall.visible_glossy = wall.visible_diffuse = wall.visible_transmission = wall.visible_shadow = False

    # The studio: a dome around the drive whose light depends on the angle from the camera, so each
    # point where the sides turn away reflects one ring of it: a lit rim (behind), the darkest shade
    # (beside), a bright band (44 degrees to the front), and an even light for the flat face. It is a
    # little brighter to the top left, the key. Only the drive sees it; the white LED also gets the key
    # as a sun. The wall gets one sun (its shadow) and an even light that nothing blocks, so the
    # shadow stays under the drive.
    for name, objects in (('drive', (body, bay, gasket, led)), ('led', (led,)), ('wall', (wall,))):
        collection = bpy.data.collections.new(name)
        for obj in objects:
            collection.objects.link(obj)
    dome(s)
    sun('led', KEY, 9.0, 30, 'led')
    sun('shadow', (0.0, -1.0, 0.12), 1.0, 16, 'wall')
    sun('wall', (0.0, -1.0, 0.0), 1.0, 0, 'wall').light_linking.blocker_collection = bpy.data.collections['wall']
    s.world = bpy.data.worlds.new('world')
    return s, (face_image, bay_image), linear


def render(s):
    """Render the still; on the CPU when the GPU has no room (another program can hold its memory)."""
    try:
        bpy.ops.render.render(write_still=True)
    except RuntimeError:
        if s.cycles.device == 'CPU':
            raise
        print('render: the GPU failed, rendering on the CPU')
        s.cycles.device = 'CPU'
        bpy.ops.render.render(write_still=True)


def render_linear(s, px, samples, probes):
    """Render at px and read the linear values at the probes (canvas px)."""
    s.render.resolution_x = s.render.resolution_y = px
    s.cycles.samples = samples
    with tempfile.TemporaryDirectory() as scratch:
        s.render.image_settings.file_format = 'OPEN_EXR'
        s.render.filepath = f'{scratch}/probe.exr'
        render(s)
        img = bpy.data.images.load(f'{scratch}/probe.exr')
        a = np.array(img.pixels[:]).reshape(px, px, 4)[::-1]
        bpy.data.images.remove(img)
    f = px / PX
    return [a[int(y * f) - 1:int(y * f) + 2, int(x * f) - 1:int(x * f) + 2, :3].mean((0, 1)) for x, y in probes]


def calibrate(s, images, linear):
    """What the lights give a flat front face (radiance = d * albedo + spec), on the face and on the
    bay; scale the lights so d is 1 on the face, and correct the albedos so the flat parts show them
    exactly."""
    probes = [(400, 420), (400, 900)]  # the face, the bay
    for image, layer in zip(images, linear):
        set_pixels(image, np.zeros(layer.shape))
    zero = render_linear(s, 256, 256, probes)
    for image, layer in zip(images, linear):
        set_pixels(image, np.full(layer.shape, 0.5))
    half = render_linear(s, 256, 256, probes)
    d = [(h - z) / 0.5 for h, z in zip(half, zero)]
    k = 1 / d[0].mean()
    for obj in s.objects:
        if obj.type == 'LIGHT':
            obj.data.energy *= k
    bpy.data.materials['studio'].node_tree.nodes['Emission'].inputs['Strength'].default_value *= k
    for image, layer, gain, spec in zip(images, linear, d, zero):
        set_pixels(image, ((layer - spec * k) / (gain * k)).clip(0, None))
    print(f'calibrate: face d={d[0]} s={zero[0]}; bay d={d[1]} s={zero[1]}; light scale {k:.3f}')


def write_png(path, rgba):
    """An 8-bit RGBA PNG (no Pillow inside Blender)."""
    import struct
    import zlib
    h, w, _ = rgba.shape
    raw = b''.join(b'\x00' + rgba[y].tobytes() for y in range(h))
    chunk = lambda tag, data: struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))
    pathlib.Path(path).write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0))
                                   + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))


def final(s, out):
    """Render at RENDER px, reduce to 1024 with a box filter in linear light, encode sRGB, dither."""
    with tempfile.TemporaryDirectory() as scratch:
        s.render.resolution_x = s.render.resolution_y = RENDER
        s.cycles.samples = SAMPLES
        s.cycles.adaptive_threshold = 0.002
        s.render.image_settings.file_format = 'OPEN_EXR'
        s.render.image_settings.color_depth = '32'
        s.render.filepath = f'{scratch}/drive.exr'
        render(s)
        img = bpy.data.images.load(f'{scratch}/drive.exr')
        a = np.array(img.pixels[:], dtype=np.float64).reshape(RENDER, RENDER, 4)[::-1]
        bpy.data.images.remove(img)
    f = RENDER // PX
    a = a.reshape(PX, f, PX, f, 4).mean((1, 3))  # premultiplied linear
    # The shadow catcher leaves a faint even shadow (about 2/255) over the whole wall while the drive is
    # in the scene. Measure it above the drive and take it off the shadow (pixels with no colour).
    floor = np.median(a[:Y0 // 2, :, 3])
    shadow = a[..., :3].sum(2) < 1e-6
    a[..., 3] = np.where(shadow, ((a[..., 3] - floor) / (1 - floor)).clip(0, 1), a[..., 3])
    alpha = a[..., 3:]
    rgb = np.where(alpha > 0, a[..., :3] / np.maximum(alpha, 1e-9), 0).clip(0, 1)
    srgb = np.where(rgb <= 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055)
    noise = np.random.default_rng(5).uniform(-0.5, 0.5, rgb.shape)
    rgba = np.concatenate([srgb * 255 + noise, alpha * 255], 2)
    write_png(out, np.rint(rgba).clip(0, 255).astype(np.uint8))


def main():
    s, images, linear = scene()
    calibrate(s, images, linear)
    # The scene's data only: a saved main file also keeps the window's state, with local folders.
    s.render.filepath = ''
    bpy.data.libraries.write(str(HERE / 'drive.blend'), {s}, compress=True)
    final(s, HERE / 'drive.png')

main()
