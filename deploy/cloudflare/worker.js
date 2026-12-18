// see.finux.tech: serves the IceLynx page. Chain data comes from rpc.finux.tech.
import page from "../vps/icelynx-web/index.html";

const headers = {
  "content-type": "text/html; charset=utf-8",
  "cache-control": "public, max-age=60",
  "content-security-policy":
    "default-src 'self'; connect-src https://rpc.finux.tech; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
};

export default {
  async fetch(request) {
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method not allowed", { status: 405 });
    }
    return new Response(page, { headers });
  },
};
