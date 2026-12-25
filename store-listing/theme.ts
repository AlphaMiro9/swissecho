// SwissEcho: der Gipfel aus dem Logo und sein Echo. Die Bergkette läuft über alle Karten weiter, die Ringe werden nach
// oben blasser. Gerechnet wird aus der Stelle auf dem ganzen Streifen, darum passen die Kanten zusammen.
import type {Theme} from 'screenshot-studio';

const ECHO = /* glsl */ `
// Höhe der Bergkette an der Stelle x, weich gerundet.
float ridge(float x) {
  // Kosinus statt Zacken: Gipfel und Täler sind gleich weich.
  return .2 + cos(x * 6.2832) * .13 + cos(x * 3.1416 + 1.1) * .05;
}
vec4 shade(vec2 p) {
  float y = p.y / u_size.y, x = p.x / u_size.x;
  float d = y - (.40 + ridge(x * .8 + .1));           // unter dem Kamm: positiv
  vec3 color = mixOklab(u_background * .8, u_ring1 * .62, smoothstep(0., .75, y));
  float clear = 1. - .8 * copyShade(p, 140.);
  // Echo: Linien über dem Kamm, jede blasser als die vorige.
  for (int i = 1; i <= 4; i++) {
    float e = d + float(i) * .062;
    float edge = smoothstep(-.0012, .0012, e);
    color = mixOklab(color, u_ring2, edge * .13 * clear * (1.1 - float(i) * .2));
  }
  // Drei Schichten wie im Logo.
  color = mixOklab(color, u_ring1, smoothstep(-.0012, .0012, d));
  color = mixOklab(color, u_ring2, smoothstep(-.0012, .0012, d - .075));
  color = mixOklab(color, u_ring3, smoothstep(-.0012, .0012, d - .15));
  color = mixOklab(color, u_background, smoothstep(.55, 1.15, y) * .55);
  return vec4(color, 1.);
}`;

export default {
  continuous: true,
  shader: {source: ECHO, uniforms: {u_ring1: 'var(--ring-1)', u_ring2: 'var(--ring-2)', u_ring3: 'var(--ring-3)'}},
} satisfies Theme;
