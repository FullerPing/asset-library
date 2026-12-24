import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

/** three's FBX loader drops roughness and metal maps. This hands them to modernize() in src/model.ts. */
function fbxRoughMetal(): Plugin {
  const anchor = "case 'AmbientColor':";
  return {
    name: "fbx-rough-metal",
    enforce: "pre",
    transform(code, id) {
      if (!/loaders[\\/]FBXLoader\.js/.test(id)) return;
      if (code.split(anchor).length !== 2) throw new Error("FBXLoader changed: update the fbx-rough-metal patch");
      return code.replace(anchor, () => "case 'ShininessExponent':\ncase 'ReflectionFactor':\nparameters.userData = { ...parameters.userData, [type]: scope.getTexture( textureMap, child.ID ) };\nbreak;\n" + anchor)
        .replace("case 'ShininessExponent': // AKA glossiness map", "");
    },
  };
}

export default defineConfig({
  plugins: [fbxRoughMetal(), react()],
  optimizeDeps: { exclude: ["three/examples/jsm/loaders/FBXLoader.js"] },
  clearScreen: false,
  server: { port: 1437, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: { target: "es2022", chunkSizeWarningLimit: 2000 },
});
