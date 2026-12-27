// Zeichnet ein Bild aus Helligkeit und zwei Farbauszügen, wie Videos sie liefern.
struct Frame {
    // Anteil der Fläche, den das Bild einnimmt; der Rest bleibt schwarz.
    size: vec2f,
    // 1, wenn das Ziel selbst nach sRGB umrechnet.
    linear: f32,
    rest: f32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var light: texture_2d<f32>;
@group(0) @binding(3) var blue: texture_2d<f32>;
@group(0) @binding(4) var red: texture_2d<f32>;

struct Corner {
    @builtin(position) place: vec4f,
    @location(0) at: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let at = vec2f(f32(index & 1u), f32(index >> 1u));
    var out: Corner;
    out.place = vec4f((at.x * 2.0 - 1.0) * frame.size.x, (1.0 - at.y * 2.0) * frame.size.y, 0.0, 1.0);
    out.at = at;
    return out;
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    // BT.709 mit eingeschränktem Umfang, die Vorgabe für Videos im Netz.
    let y = (textureSample(light, smooth_, in.at).r - 0.0627451) * 1.1643836;
    let u = textureSample(blue, smooth_, in.at).r - 0.5019608;
    let v = textureSample(red, smooth_, in.at).r - 0.5019608;
    let rgb = clamp(vec3f(y + 1.7927411 * v, y - 0.2132486 * u - 0.5329093 * v, y + 2.1124018 * u), vec3f(0.0), vec3f(1.0));
    let straight = select(rgb / 12.92, pow((rgb + 0.055) / 1.055, vec3f(2.4)), rgb > vec3f(0.04045));
    return vec4f(mix(rgb, straight, frame.linear), 1.0);
}
