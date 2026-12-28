import "server-only";
import type { BitcoinSnapshot, Reading } from "./snapshot.gen";

export type MissingReason = Extract<Reading, { status: "unavailable" }>["reason"];

export async function getSnapshot(): Promise<BitcoinSnapshot | null> {
  const { API_URL, API_TOKEN } = process.env;
  if (!API_URL || !API_TOKEN) {
    console.error("Set API_URL and API_TOKEN.");
    return null;
  }

  try {
    const response = await fetch(`${API_URL}/v1/snapshot`, {
      headers: { Authorization: `Bearer ${API_TOKEN}` },
      next: { revalidate: 300 },
      signal: AbortSignal.timeout(5000),
    });
    if (!response.ok) {
      console.error(`Snapshot request answered ${response.status}.`);
      return null;
    }
    // Only the version is checked. The rest is trusted to follow the schema.
    const snapshot = (await response.json()) as BitcoinSnapshot;
    if (snapshot.schema_version !== 1) {
      console.error(`Unsupported schema_version ${snapshot.schema_version}.`);
      return null;
    }
    return snapshot;
  } catch (error) {
    console.error("Snapshot could not be read:", error);
    return null;
  }
}
