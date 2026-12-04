import type { NextConfig } from "next";

// Static export for Tauri `frontendDist` (`../frontend/out`).
// Next 16 disallows cacheComponents/partialPrefetching with `output: "export"`.
const nextConfig: NextConfig = {
  output: "export",
  images: { unoptimized: true },
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
