#!/usr/bin/env node
import {pathToFileURL} from "node:url";
import {initializeHost} from "./runtime.mjs";
import {publishPlayerBundle,publicOrigin,publishBrowserPlayerPage} from "./remote-assets.mjs";
import {startCompileOperation} from "./compile-operation.mjs";
import {
  TOOL_NAME, RESOURCE_URI, LEGACY_RESOURCE_URIS, buildPreviewResourceResult, previewCsp, getPreviewMedia, stopManagedVideoPreview,
} from "./preview.mjs";

const runtime=await initializeHost(process.argv[2]);
const {normalizeReviewConfig}=runtime.review;
const load=async name=>import(pathToFileURL(runtime.require.resolve(name)).href);
const [{McpServer},{StdioServerTransport},{registerAppResource,registerAppTool},{z}]=await Promise.all([
 load("@modelcontextprotocol/server"),load("@modelcontextprotocol/server/stdio"),
 load("@modelcontextprotocol/ext-apps/server"),load("zod"),
]);
const server = new McpServer({ name: "markcut", version: "3.2.0" });
process.once("exit", stopManagedVideoPreview);
// Stdio clients commonly terminate the server via SIGTERM rather than EOF.
// Node's default signal termination does not reliably run exit handlers.
for (const signal of ["SIGTERM", "SIGINT"]) {
  process.once(signal, () => { stopManagedVideoPreview(); process.exit(0); });
}
process.stdin.once("end", stopManagedVideoPreview);
process.stdin.once("close", stopManagedVideoPreview);

// Discoverable at federation startup: unlike dynamically added resource URIs,
// an app-only tool remains routable for every independently identified preview.
server.registerTool(
  "markcut.preview.media",
  {
    description: "Read compiled Remotion scene data for an existing Markcut preview revision.",
    inputSchema: z.object({contentHash:z.string().regex(/^[a-f0-9]{64}$/)}),
    _meta: { ui: { visibility: ["app"] } },
  },
  async ({contentHash}) => {
    try {
      // Mobile clients need the current published player without a server-owned
      // review session. Both resources are immutable and keyed by contentHash.
      const media=getPreviewMedia(contentHash);
      media.playerUrl=publishPlayerBundle(runtime.player.playerBundlePath,publicOrigin());
      return {content:[{type:"text",text:"Preview media ready"}], structuredContent:media};
    } catch (error) {
      return {isError:true,content:[{type:"text",text:error.message||String(error)}]};
    }
  },
);

registerAppTool(
  server,
  TOOL_NAME,
  {
    description: "Compile and publish Markcut preview from video.md. With readonly:true, publish without review; the existing Markcut Player provides WebMCP in supported browser contexts. browserUrl opens the shared Player directly from a mounted Markcut .md in a browser, or via its single generic HTML bootstrap for unmounted sources. Browser lifecycle is caller-owned. With review enabled, use ui/message or a caller-bound event envelope; Markcut does not interpret event type or payload.",
    inputSchema: z.object({
      path: z.string().describe("Absolute .md path or host HTTPS mounted file URL; the embedding host may adapt single media files"),
      title: z.string().trim().min(1).max(160).optional().describe("Optional display title for Preview and mobile Review Inbox."),
      mode: z.enum(["questions"]).optional().describe("Render scene titles as Markdown questions, with answer fields and only Submit."),
      readonly: z.boolean().optional().describe("View-only preview: no review controls, external review delivery."),
      review: z.object({delivery:z.enum(["text","event"]).optional(),eventTemplate:z.object({type:z.string(),source:z.string(),data:z.record(z.string(),z.unknown()),responseKey:z.string().optional()}).optional(),
      }).optional(),
    }),
    _meta: {
      ui: { resourceUri: RESOURCE_URI },
    },
  },
  async ({ path, title, mode, review, readonly }) => {
    try {
      if (readonly && review !== undefined)
        throw new Error("Read-only preview cannot request review delivery");
      const config={...normalizeReviewConfig(review),...(readonly ? {readonly:true} : {}),...(title ? {title} : {}),...(mode ? {mode} : {})};
      const operation=startCompileOperation(path,config);
      // The existing MCP Preview UI is the only published player surface.
      // File Server continues to serve unchanged /files paths.
      const browserUrl=publishBrowserPlayerPage(operation.path);
      const payload={...operation,browserUrl};
      return {
        content: [{ type: "text", text: `Compilation started: ${operation.path}` }],
        structuredContent: payload,
        _meta: {
          ui: { resourceUri: RESOURCE_URI, props: payload },
          "ui/resourceUri": RESOURCE_URI,
        },
      };
    } catch (error) {
      return {
        isError: true,
        content: [{ type: "text", text: error instanceof Error ? error.message : String(error) }],
      };
    }
  },
);

// All historical static entrypoints resolve to the latest bridge/player HTML.
// Register at startup so federation can discover every alias.
for (const uri of [RESOURCE_URI, ...LEGACY_RESOURCE_URIS]) {
  registerAppResource(
    server,
    `Markcut video review (latest; alias ${uri})`,
    uri,
    {
      _meta: {
        ui: {
          prefersBorder: true,
          csp: previewCsp(),
        },
      },
    },
    async () => buildPreviewResourceResult(uri),
  );
}

await server.connect(new StdioServerTransport());
