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

void main() {
  vec2 uv = (gl_FragCoord.xy / (u_resolution * u_pixelRatio)) * 2.0 - 1.0;
  uv.x *= u_resolution.x / max(u_resolution.y, 1.0);
  float t = u_time * u_speed;
  vec2 p = uv;
  p.y += 0.18 * sin(p.x * 2.4 + t * 0.62);
  p.x += 0.14 * sin(p.y * 3.05 - t * 0.48);
  p.y += 0.08 * sin(p.x * 5.1 - t * 0.33);
  float w1 = sin(p.x * 3.6 + p.y * 1.15 + t * 0.72);
  float w2 = sin(p.x * 1.2 - p.y * 3.8 - t * 0.51);
  float w3 = sin((p.x + p.y) * 2.05 + t * 0.38);
  float v = w1 * 0.42 + w2 * 0.34 + w3 * 0.24;
  v = v * 0.5 + 0.5;
  vec3 col = mix(u_colorBack * 0.4, u_colorA, smoothstep(0.12, 0.48, v));
  col = mix(col, u_colorB, smoothstep(0.38, 0.72, v));
  col = mix(col, u_colorC, smoothstep(0.66, 0.94, v) * 0.55);
  fragColor = vec4(col, 1.0);
}
