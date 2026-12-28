#version 300 es
precision mediump float;

uniform float u_time;
uniform vec2 u_resolution;
uniform float u_pixelRatio;
uniform vec3 u_colorA;
uniform vec3 u_colorB;
uniform vec3 u_colorC;
uniform vec3 u_colorBack;
uniform float u_speed;

out vec4 fragColor;

vec2 hash2(vec2 p) {
  p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
  return fract(sin(p) * 43758.5453);
}

void main() {
  vec2 uv = (gl_FragCoord.xy / (u_resolution * u_pixelRatio));
  uv.x *= u_resolution.x / max(u_resolution.y, 1.0);
  float t = u_time * u_speed;
  float scale = 6.2;
  vec2 p = uv * scale;
  vec2 n = floor(p);
  vec2 f = fract(p);
  float minD = 8.0;
  float minD2 = 8.0;
  vec2 winner = vec2(0.0);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 g = vec2(float(i), float(j));
      vec2 o = hash2(n + g);
      o = 0.5 + 0.5 * sin(t * 0.55 + 6.28318 * o);
      vec2 r = g + o - f;
      float d = dot(r, r);
      if (d < minD) {
        minD2 = minD;
        minD = d;
        winner = o;
      } else if (d < minD2) {
        minD2 = d;
      }
    }
  }
  float grout = smoothstep(0.0, 0.07, sqrt(minD2) - sqrt(minD));
  vec3 cell = mix(u_colorA, u_colorB, winner.x);
  cell = mix(cell, u_colorC, winner.y * 0.65);
  vec3 col = mix(u_colorBack * 0.28, cell, grout);
  fragColor = vec4(col, 1.0);
}
