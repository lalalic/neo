import {defineConfig} from 'vitest/config';
export default defineConfig({test:{include:['skills/mcp-wrapper/markcut-host/test/*.test.{ts,mjs}'],setupFiles:['skills/mcp-wrapper/markcut-host/test/fixture.mjs'],pool:'forks',fileParallelism:false,testTimeout:30000}});
