// SwissEcho: der Gipfel aus dem Logo mit seinem Echo, flach wie auf einem Plakat. Ein Berg steht jeweils hinter den
// Karten mit dem Text unten, die Täler lassen den anderen oben Platz. Gerechnet auf dem ganzen Streifen, damit die
// Kanten zusammenpassen.
import type {Theme} from 'screenshot-studio';

const PLAKAT = /* glsl */ `
float layer(float d, float at) { return smoothstep(-.8, .8, (d - at) * u_size.y); }
vec4 shade(vec2 p) {
  float y = p.y / u_size.y, x = p.x / u_size.x;
  // Gerade Flanken, gerundete Spitze wie im Logo; alle zwei Karten ein Gipfel, in der Mitte der Karte.
  float a = abs(mod(x - .5, 2.) - 1.);
  float flank = sqrt(a * a + .006);
  float valley = 1. - sqrt((1. - a) * (1. - a) + .006);
  float d = y - (.20 + .52 * mix(flank, valley, smoothstep(.35, .65, a)));
  vec3 c = u_background;
  c = mix(c, u_e1, layer(d, 0.));
  c = mix(c, u_e2, layer(d, .075));
  c = mix(c, u_e3, layer(d, .15));
  c = mix(c, u_e4, layer(d, .225));
  return vec4(c, 1.);
}`;

export default {
  continuous: true,
  shader: {source: PLAKAT, uniforms: {u_e1: 'var(--echo-1)', u_e2: 'var(--echo-2)', u_e3: 'var(--echo-3)', u_e4: 'var(--echo-4)'}},
} satisfies Theme;
