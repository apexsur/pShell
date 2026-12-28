// SPDX-License-Identifier: AGPL-3.0-or-later
// What the scenes are made of.
#include <metal_stdlib>
using namespace metal;
struct U { uint w, h, frame, spp; float cx, cy, zoom, dist; float ex, ey, expo, row; };
struct Mat { float3 alb; float3 f0; float rough; float metal; float3 em; };
inline float rad(float d) { return d * 0.017453293; }
inline uint pcg(thread uint& s) { s = s * 747796405u + 2891336453u; uint w = ((s >> ((s >> 28) + 4u)) ^ s) * 277803737u; return (w >> 22) ^ w; }
inline float rn(thread uint& s) { return float(pcg(s) >> 8) / 16777216.0; }
inline float2 ro(float2 p, float deg) { float a = rad(deg), c = cos(a), s = sin(a); return float2(c * p.x + s * p.y, -s * p.x + c * p.y); }
inline float box2(float2 p, float2 b) { float2 q = abs(p) - b; return length(max(q, 0.)) + min(max(q.x, q.y), 0.); }
// A box with round corners, a line with round ends, and a flat shape made `h` high to each side with an edge of `r`.
inline float rb(float2 p, float2 c, float2 b, float r) { return box2(p - c, b - r) - r; }
inline float seg(float2 p, float2 a, float2 b) { float2 q = p - a, e = b - a; return length(q - e * clamp(dot(q, e) / dot(e, e), 0., 1.)); }
inline float extr(float d, float z, float h, float r) { float2 w = float2(d + r, abs(z) - h + r); return min(max(w.x, w.y), 0.) + length(max(w, 0.)) - r; }
inline float sup(float2 p, float R) { float2 q = abs(p) / R; float n = 4.8; return (pow(pow(q.x, n) + pow(q.y, n), 1. / n) - 1.) * R; }
// Both together with a soft joint, and one without the other.
inline float smn(float a, float b, float k) { float h = max(k - abs(a - b), 0.) / k; return min(a, b) - h * h * k * .25; }
inline float smx(float a, float b, float k) { return -smn(-a, -b, k); }
inline float tri(float2 p, float2 a, float2 b, float2 c) {
    float2 e0 = b - a, e1 = c - b, e2 = a - c, v0 = p - a, v1 = p - b, v2 = p - c;
    float2 q0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0., 1.), q1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0., 1.), q2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0., 1.);
    float s = sign(e0.x * e2.y - e0.y * e2.x);
    float2 d = min(min(float2(dot(q0, q0), s * (v0.x * e0.y - v0.y * e0.x)), float2(dot(q1, q1), s * (v1.x * e1.y - v1.y * e1.x))), float2(dot(q2, q2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}
// A telephone's handset, open to the upper right. It is drawn straight and then bent around a point, so that its
// back is one curve from end to end: `thick` is half of the grip, and the two cups only grow inwards.
inline float handset(float2 q, float thick, float cup) {
    float2 t = ro(q - float2(.055, .055), -45.), c = t - float2(0, .62); float R = 1.00;
    float2 u = float2(abs(atan2(c.x, -c.y)) * R, R - length(c));
    float grip = rb(u, float2(0, thick), float2(.78, thick), thick * .8), end = rb(u, float2(.78 - cup, .235), float2(cup, .235), .095);
    // Where both end at the same line the soft joint would bulge, so that line cuts it.
    return max(smn(grip, end, .15), rb(u, float2(0, .235), float2(.78, .235), .10)) * .86;
}
// What both the carved and the flat icons have, with the round end `k` thicker or thinner.
inline float cloud(float2 q) { return smn(smn(length(q - float2(-.24, -.08)) - .27, length(q - float2(.13, .04)) - .36, .06), rb(q, float2(0, -.24), float2(.62, .21), .20), .06); }
inline float person(float2 q) { return min(length(q - float2(0, .22)) - .17, max(rb(q, float2(0, -.32), float2(.32, .30), .28), -.30 - q.y)); }
inline float tick(float2 q, float s) { return min(seg(q, float2(-.32, .00) * s, float2(-.08, -.25) * s), seg(q, float2(-.08, -.25) * s, float2(.36, .25) * s)); }
inline float letter(float2 q) { return min(min(seg(q, float2(-.52, -.44), float2(-.16, .48)), seg(q, float2(-.16, .48), float2(.20, -.44))), seg(q, float2(-.37, -.13), float2(.05, -.13))); }
inline float arrow(float2 q, float2 a, float2 b, float w) { float2 e = normalize(b - a), n = float2(-e.y, e.x); return min(seg(q, a, b), min(seg(q, b, b - e * w + n * w), seg(q, b, b - e * w - n * w))); }
inline float burst(float2 q, float r, float w) { float d = length(q) - r; for (int i = 0; i < 4; i++) { float2 t = ro(q, 45. * i); d = min(d, seg(t, float2(0, -r - .24), float2(0, r + .24)) - w); } return d; }
inline float globe(float2 q, float r) { float e = abs(length(q * float2(2.15, 1.)) - r) * .62; return max(min(min(e, abs(q.y)), abs(q.x)), length(q) - r); }
inline float page(float2 q) { return smx(rb(q, float2(0), float2(.53, .68), .12), (q.x + q.y - .86) * .7071, .02); }
inline float fold(float2 q) { return max(tri(q, float2(.20, .66), float2(.51, .35), float2(.22, .37)) - .02, (q.x + q.y - .86) * .7071); }
inline float gamepad(float2 q) { float2 t = float2(abs(q.x), q.y); return smn(rb(q, float2(0, .10), float2(.62, .30), .28), length(t - float2(.52, -.16)) - .25, .16); }
inline float palette(float2 q) { float d = smn(length(q * float2(.94, 1.06) - float2(-.02, .02)) - .66, 9., .1); return smx(d, .17 - length(q - float2(.38, -.38)), .10); }
inline float leaf(float2 q, float s) { q.x *= s; return smx(rb(q, float2(.36, -.02), float2(.37, .50), .09), (q.y - .40 - .16 * sin(q.x * 4.2)) * .9, .04); }
inline float pin(float2 q) { float2 c = q - float2(0, .24); return smn(length(c) - .36, tri(q, float2(-.27, .02), float2(.27, .02), float2(0, -.50)) - .03, .10); }
