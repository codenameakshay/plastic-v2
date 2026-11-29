import { useLayoutEffect, useRef } from "react";
import { Canvas as RealCanvas } from "@react-three/fiber";
import { allowed, canvases, warmComponents } from "./core.js";

let tokens = 0;

function Sentinel({ entry, token }) {
  useLayoutEffect(() => {
    entry.committed = token;
  });
  return null;
}

// frameloop is "never": the scene renders only when settle() asks, once per requested time.
export function Canvas({ camera = {}, children, gl, style, ...rest }) {
  const ref = useRef(null);
  ref.current ??= { state: null, committed: 0, token: 0, camera: {} };
  const entry = ref.current;
  entry.token = ++tokens;
  entry.camera = camera;
  useLayoutEffect(() => {
    canvases.add(entry);
    return () => canvases.delete(entry);
  }, []);
  return (
    <RealCanvas
      {...rest}
      frameloop="never"
      dpr={1}
      resize={{ scroll: false, debounce: 0 }}
      gl={{ preserveDrawingBuffer: true, ...gl }}
      onCreated={(state) => {
        entry.state = state;
      }}
      style={{ width: "100%", height: "100%", ...style }}
    >
      {children}
      <Sentinel entry={entry} token={entry.token} />
    </RealCanvas>
  );
}
allowed.add(Canvas);
warmComponents.add(Canvas);
