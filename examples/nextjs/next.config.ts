import type { NextConfig } from "next";

const config: NextConfig = {
  // Without these, `next dev` writes files into the project.
  agentRules: false,
  experimental: { agentUpgrade: false },
};

export default config;
