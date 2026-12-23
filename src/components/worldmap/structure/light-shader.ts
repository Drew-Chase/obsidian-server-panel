// The light of a fragment, built the way the game fills its light texture: sky and block light each go through the brightness
// curve, block light takes the game's warm tint, and the result is lifted a little toward grey and through the brightness
// setting. On top of that sits an ambient floor the game does not have, so an unlit cave is dim instead of black.

import type { IUniform } from "three";

/** Light levels arrive in sixteenths, so level 15 is 240. */
export const LIGHT_GLSL = /* glsl */ `uniform float uAmbient;
uniform float uGamma;
uniform float uSky;
uniform float uSkylight;
uniform float uDimensionAmbient;

float levelCurve(float level) {
  float t = clamp(level / 240.0, 0.0, 1.0);
  return mix(uDimensionAmbient, 1.0, t / (4.0 - 3.0 * t));
}

vec3 lightColour(float sky, float block) {
  float skyLight = levelCurve(sky * uSkylight) * (uSky * 0.95 + 0.05);
  float blockLight = levelCurve(block) * 1.5;
  vec3 colour = vec3(
    blockLight,
    blockLight * ((blockLight * 0.6 + 0.4) * 0.6 + 0.4),
    blockLight * (blockLight * blockLight * 0.6 + 0.4)
  );
  colour += mix(vec3(uSky, uSky, 1.0), vec3(1.0), 0.35) * skyLight;
  colour = clamp(mix(colour, vec3(0.75), 0.04), 0.0, 1.0);
  vec3 inverse = 1.0 - colour;
  colour = mix(colour, 1.0 - inverse * inverse * inverse * inverse, uGamma);
  colour = clamp(mix(colour, vec3(0.75), 0.04), 0.0, 1.0);
  return uAmbient + (1.0 - uAmbient) * colour;
}
`;

/** What the viewer's lighting controls set. */
export interface LightSettings {
  /** 0 is the game's darkest setting, 1 its brightest. It also raises the ambient floor. */
  brightness: number;
  night: boolean;
}

export const DEFAULT_LIGHT: LightSettings = { brightness: 0.5, night: false };

/** How bright the sky is at night, as the game darkens it. */
const NIGHT_SKY = 0.2;
/** The ambient floor at full brightness. */
const AMBIENT_AT_FULL = 0.5;

/** One set of uniforms shared by every cell material, so a change reaches all of them at once. */
export type LightUniforms = Record<"uAmbient" | "uGamma" | "uSky" | "uSkylight" | "uDimensionAmbient", IUniform<number>>;

export function createLightUniforms(): LightUniforms {
  const uniforms: LightUniforms = {
    uAmbient: { value: 0 },
    uGamma: { value: 0 },
    uSky: { value: 1 },
    uSkylight: { value: 1 },
    uDimensionAmbient: { value: 0 },
  };
  applyLightSettings(uniforms, DEFAULT_LIGHT);
  return uniforms;
}

export function applyLightSettings(uniforms: LightUniforms, settings: LightSettings): void {
  const brightness = Math.min(Math.max(settings.brightness, 0), 1);
  uniforms.uGamma.value = brightness;
  uniforms.uAmbient.value = AMBIENT_AT_FULL * brightness;
  uniforms.uSky.value = settings.night ? NIGHT_SKY : 1;
}

/** Takes what the dimension's block table says about its light: its ambient level, and whether it has a sky. */
export function applyDimensionLight(uniforms: LightUniforms, ambient: number, skylight: boolean): void {
  uniforms.uDimensionAmbient.value = ambient;
  uniforms.uSkylight.value = skylight ? 1 : 0;
}
