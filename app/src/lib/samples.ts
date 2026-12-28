// What the cards in Settings, Appearance show when no songs are playing.
import type { Measure } from "./waveform";

const picture = (shapes: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">${shapes}</svg>`)}`;

/** Two plain drawn covers, unlike enough to see one turn into the other. */
export const SAMPLE_COVERS: [string, string] = [
  picture(`<path fill="#1d3f72" d="M0 0h256v256H0z"/><circle cx="176" cy="96" r="46" fill="#f3c98b"/><path fill="#122a4f" d="M0 176 70 116l62 60 48-34 76 58v56H0z"/>`),
  picture(`<path fill="#d9714a" d="M0 0h256v256H0z"/><path fill="#f5e2c8" d="M48 48h70v160H48z"/><path fill="#5a2233" d="M138 88h70v120h-70z"/>`),
];

/** One song's waveform, as each measure draws it. */
export const SAMPLE_WAVES: Record<Measure, number[]> = {
  level: [0.08, 0.07, 0.04, 0.22, 0.41, 0.4, 0.43, 0.43, 0.4, 0.16, 0.21, 0.26, 0.88, 0.85, 0.86, 0.88, 0.81, 0.84, 0.76, 0.66, 0.64, 0.71, 0.95, 0.89, 0.99, 1, 0.93, 0.88, 0.12, 0.04],
  tops: [0.3, 0.28, 0.23, 0.42, 0.57, 0.54, 0.55, 0.58, 0.57, 0.46, 0.52, 0.58, 0.86, 0.85, 0.89, 0.89, 0.81, 0.85, 0.74, 0.62, 0.61, 0.76, 0.95, 0.89, 0.96, 1, 0.94, 0.88, 0.31, 0.19],
  heard: [0.11, 0.1, 0.06, 0.2, 0.35, 0.33, 0.36, 0.36, 0.35, 0.29, 0.36, 0.4, 0.82, 0.77, 0.82, 0.84, 0.75, 0.79, 0.57, 0.38, 0.37, 0.57, 0.96, 0.87, 0.98, 1, 0.91, 0.88, 0.1, 0.04],
};
