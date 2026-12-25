// Magnetic declination (° east of true north) from the World Magnetic Model 2025: NOAA NCEI and the
// British Geological Survey, public domain. Pure; what runways are numbered with (runwayNames.ts).
// The coefficients are WMM2025.COF from
// https://www.ncei.noaa.gov/products/world-magnetic-model, as published; the model covers 2025 to
// 2030 (the next one replaces them), and a later date gets 2030's value.

/** n, m, g, h (nT) at 2025.0, and their change per year. */
const WMM2025 = `
1 0 -29351.8 0.0 12.0 0.0
1 1 -1410.8 4545.4 9.7 -21.5
2 0 -2556.6 0.0 -11.6 0.0
2 1 2951.1 -3133.6 -5.2 -27.7
2 2 1649.3 -815.1 -8.0 -12.1
3 0 1361.0 0.0 -1.3 0.0
3 1 -2404.1 -56.6 -4.2 4.0
3 2 1243.8 237.5 0.4 -0.3
3 3 453.6 -549.5 -15.6 -4.1
4 0 895.0 0.0 -1.6 0.0
4 1 799.5 278.6 -2.4 -1.1
4 2 55.7 -133.9 -6.0 4.1
4 3 -281.1 212.0 5.6 1.6
4 4 12.1 -375.6 -7.0 -4.4
5 0 -233.2 0.0 0.6 0.0
5 1 368.9 45.4 1.4 -0.5
5 2 187.2 220.2 0.0 2.2
5 3 -138.7 -122.9 0.6 0.4
5 4 -142.0 43.0 2.2 1.7
5 5 20.9 106.1 0.9 1.9
6 0 64.4 0.0 -0.2 0.0
6 1 63.8 -18.4 -0.4 0.3
6 2 76.9 16.8 0.9 -1.6
6 3 -115.7 48.8 1.2 -0.4
6 4 -40.9 -59.8 -0.9 0.9
6 5 14.9 10.9 0.3 0.7
6 6 -60.7 72.7 0.9 0.9
7 0 79.5 0.0 -0.0 0.0
7 1 -77.0 -48.9 -0.1 0.6
7 2 -8.8 -14.4 -0.1 0.5
7 3 59.3 -1.0 0.5 -0.8
7 4 15.8 23.4 -0.1 0.0
7 5 2.5 -7.4 -0.8 -1.0
7 6 -11.1 -25.1 -0.8 0.6
7 7 14.2 -2.3 0.8 -0.2
8 0 23.2 0.0 -0.1 0.0
8 1 10.8 7.1 0.2 -0.2
8 2 -17.5 -12.6 0.0 0.5
8 3 2.0 11.4 0.5 -0.4
8 4 -21.7 -9.7 -0.1 0.4
8 5 16.9 12.7 0.3 -0.5
8 6 15.0 0.7 0.2 -0.6
8 7 -16.8 -5.2 -0.0 0.3
8 8 0.9 3.9 0.2 0.2
9 0 4.6 0.0 -0.0 0.0
9 1 7.8 -24.8 -0.1 -0.3
9 2 3.0 12.2 0.1 0.3
9 3 -0.2 8.3 0.3 -0.3
9 4 -2.5 -3.3 -0.3 0.3
9 5 -13.1 -5.2 0.0 0.2
9 6 2.4 7.2 0.3 -0.1
9 7 8.6 -0.6 -0.1 -0.2
9 8 -8.7 0.8 0.1 0.4
9 9 -12.9 10.0 -0.1 0.1
10 0 -1.3 0.0 0.1 0.0
10 1 -6.4 3.3 0.0 0.0
10 2 0.2 0.0 0.1 -0.0
10 3 2.0 2.4 0.1 -0.2
10 4 -1.0 5.3 -0.0 0.1
10 5 -0.6 -9.1 -0.3 -0.1
10 6 -0.9 0.4 0.0 0.1
10 7 1.5 -4.2 -0.1 0.0
10 8 0.9 -3.8 -0.1 -0.1
10 9 -2.7 0.9 -0.0 0.2
10 10 -3.9 -9.1 -0.0 -0.0
11 0 2.9 0.0 0.0 0.0
11 1 -1.5 0.0 -0.0 -0.0
11 2 -2.5 2.9 0.0 0.1
11 3 2.4 -0.6 0.0 -0.0
11 4 -0.6 0.2 0.0 0.1
11 5 -0.1 0.5 -0.1 -0.0
11 6 -0.6 -0.3 0.0 -0.0
11 7 -0.1 -1.2 -0.0 0.1
11 8 1.1 -1.7 -0.1 -0.0
11 9 -1.0 -2.9 -0.1 0.0
11 10 -0.2 -1.8 -0.1 0.0
11 11 2.6 -2.3 -0.1 0.0
12 0 -2.0 0.0 0.0 0.0
12 1 -0.2 -1.3 0.0 -0.0
12 2 0.3 0.7 -0.0 0.0
12 3 1.2 1.0 -0.0 -0.1
12 4 -1.3 -1.4 -0.0 0.1
12 5 0.6 -0.0 -0.0 -0.0
12 6 0.6 0.6 0.1 -0.0
12 7 0.5 -0.1 -0.0 -0.0
12 8 -0.1 0.8 0.0 0.0
12 9 -0.4 0.1 0.0 -0.0
12 10 -0.2 -1.0 -0.1 -0.0
12 11 -1.3 0.1 -0.0 0.0
12 12 -0.7 0.2 -0.1 -0.1
`;
const EPOCH = 2025;
const LAST = 2030;
const DEGREE = 12;

const RAD = Math.PI / 180;
/** The model's reference sphere, and the WGS-84 ellipsoid (m). */
const SPHERE = 6371200;
const A = 6378137;
const F = 1 / 298.257223563;

let coefficients: number[][] | undefined;

const yearNow = () => 1970 + Date.now() / (365.2425 * 86400e3);

/** Declination (°, east positive) at a place, `altM` meters above the ellipsoid, in decimal `year`. */
export function declinationDeg(lat: number, lon: number, year = yearNow(), altM = 0): number {
  coefficients ??= WMM2025.trim()
    .split("\n")
    .map((l) => l.split(" ").map(Number));
  const t = Math.min(LAST, Math.max(EPOCH, year)) - EPOCH;

  // Geodetic to geocentric: distance from the Earth's center, and latitude there.
  const phi = lat * RAD;
  const e2 = F * (2 - F);
  const rc = A / Math.sqrt(1 - e2 * Math.sin(phi) ** 2);
  const p = (rc + altM) * Math.cos(phi);
  const z = (rc * (1 - e2) + altM) * Math.sin(phi);
  const r = Math.hypot(p, z);
  const phiC = Math.atan2(z, p);
  const cos = Math.sin(phiC); // of the colatitude
  const sin = Math.max(1e-10, Math.cos(phiC));

  // Schmidt semi-normalized Legendre functions P[n][m], and their derivatives by colatitude.
  const P: number[][] = [[1]];
  const dP: number[][] = [[0]];
  for (let n = 1; n <= DEGREE; n++) {
    P[n] = [];
    dP[n] = [];
    for (let m = 0; m < n; m++) {
      const k = Math.sqrt(n * n - m * m);
      const back = Math.sqrt((n - 1) ** 2 - m * m);
      P[n][m] = ((2 * n - 1) * cos * P[n - 1][m] - back * (P[n - 2]?.[m] ?? 0)) / k;
      dP[n][m] = ((2 * n - 1) * (cos * dP[n - 1][m] - sin * P[n - 1][m]) - back * (dP[n - 2]?.[m] ?? 0)) / k;
    }
    const k = n === 1 ? 1 : Math.sqrt((2 * n - 1) / (2 * n));
    P[n][n] = k * sin * P[n - 1][n - 1];
    dP[n][n] = k * (sin * dP[n - 1][n - 1] + cos * P[n - 1][n - 1]);
  }

  // The field on the sphere: north, east, down.
  let north = 0;
  let east = 0;
  let down = 0;
  for (const [n, m, g0, h0, dg, dh] of coefficients) {
    const g = g0 + t * dg;
    const h = h0 + t * dh;
    const scale = (SPHERE / r) ** (n + 2);
    const c = Math.cos(m * lon * RAD);
    const s = Math.sin(m * lon * RAD);
    north += scale * (g * c + h * s) * dP[n][m];
    east += (scale * m * (g * s - h * c) * P[n][m]) / sin;
    down -= scale * (n + 1) * (g * c + h * s) * P[n][m];
  }
  // Level with the ellipsoid.
  const tilt = phiC - phi;
  return Math.atan2(east, north * Math.cos(tilt) - down * Math.sin(tilt)) / RAD;
}
