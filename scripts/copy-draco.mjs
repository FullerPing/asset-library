import { cpSync } from "node:fs";
// The Draco decoder has to be served as plain files next to the app.
cpSync("node_modules/three/examples/jsm/libs/draco/gltf", "public/draco", { recursive: true });
