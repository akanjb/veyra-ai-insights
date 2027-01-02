import { useId, useImperativeHandle, useRef, type Ref } from "react";

import { AT_REST, type LogoPose } from "./logo-motion";

/** Draws another moment of the logo without rendering the component again. */
export interface LogoHandle {
  draw: (pose: LogoPose) => void;
}

type Stroke = LogoPose["left"];

function setAll(element: Element | null | undefined, values: Record<string, string | number>) {
  for (const [name, value] of Object.entries(values)) element?.setAttribute(name, String(value));
}

function lineValues({ x1, y1, x2, y2, width }: Stroke) {
  return { x1, y1, x2, y2, "stroke-width": width };
}

function gradientValues({ gradient: [x1, y1, x2, y2] }: Stroke) {
  return { x1, y1, x2, y2 };
}

function drawStroke(svg: SVGSVGElement, name: string, stroke: Stroke) {
  setAll(svg.querySelector(`line[data-part="${name}"]`), lineValues(stroke));
  const gradient = svg.querySelector(`linearGradient[data-part="${name}"]`);
  setAll(gradient, gradientValues(stroke));
  stroke.stops.forEach(([colour, offset], i) => {
    setAll(gradient?.children[i], { "stop-color": colour, offset });
  });
}

function drawPose(svg: SVGSVGElement, pose: LogoPose) {
  drawStroke(svg, "left", pose.left);
  pose.bars.forEach((stroke, i) => {
    drawStroke(svg, `bar-${String(i)}`, stroke);
  });
  svg.querySelector(`[data-part="split"]`)?.setAttribute("display", pose.folded ? "none" : "");
  setAll(svg.querySelector("feDropShadow"), { "flood-opacity": pose.shadow });
  setAll(svg.querySelector("ellipse"), { opacity: pose.glow });
}

/** A line of the logo; `id` names its gradient. */
function Line({ part, id, stroke }: { part: string; id: string; stroke: Stroke }) {
  const { "stroke-width": strokeWidth, ...ends } = lineValues(stroke);
  return (
    <line
      data-part={part}
      {...ends}
      strokeWidth={strokeWidth}
      stroke={`url(#${id}-${part})`}
      strokeLinecap="round"
    />
  );
}

/** The direction and colours of one line of the logo. */
function LineGradient({ part, id, stroke }: { part: string; id: string; stroke: Stroke }) {
  return (
    <linearGradient
      id={`${id}-${part}`}
      data-part={part}
      gradientUnits="userSpaceOnUse"
      {...gradientValues(stroke)}
    >
      {stroke.stops.map(([colour, offset], i) => (
        <stop key={i} stopColor={colour} offset={offset} />
      ))}
    </linearGradient>
  );
}

/** The colours and the shadow that stay the same while the logo moves. */
function TileDefs({ id }: { id: string }) {
  return (
    <>
      <linearGradient
        id={`${id}-tile`}
        gradientUnits="userSpaceOnUse"
        x1="0"
        y1="0"
        x2="380"
        y2="1024"
      >
        <stop offset="0" stopColor="#1a1d33" />
        <stop offset="1" stopColor="#07080f" />
      </linearGradient>
      <linearGradient
        id={`${id}-rim`}
        gradientUnits="userSpaceOnUse"
        x1="0"
        y1="0"
        x2="0"
        y2="1024"
      >
        <stop offset="0" stopColor="#fff" stopOpacity="0.22" />
        <stop offset="0.4" stopColor="#fff" stopOpacity="0.05" />
        <stop offset="1" stopColor="#fff" stopOpacity="0.02" />
      </linearGradient>
      <radialGradient id={`${id}-glow`}>
        <stop offset="0" stopColor="#5b5ff0" />
        <stop offset="1" stopColor="#5b5ff0" stopOpacity="0" />
      </radialGradient>
      <filter
        id={`${id}-shadow`}
        filterUnits="userSpaceOnUse"
        x="0"
        y="0"
        width="1024"
        height="1024"
      >
        <feDropShadow
          dx="-22"
          dy="4"
          stdDeviation="24"
          floodColor="#05061a"
          floodOpacity={AT_REST.shadow}
        />
      </filter>
    </>
  );
}

/**
 * The logo (the same drawing as `src-tauri/app-icon.svg`, which the app icons are made
 * from). Motion goes through its handle and sets attributes only, so it works under the
 * content security policy and renders nothing again.
 */
export function LogoMark({ className, ref }: { className?: string; ref?: Ref<LogoHandle> }) {
  const id = useId();
  const svg = useRef<SVGSVGElement>(null);
  useImperativeHandle(ref, () => ({
    draw: (pose) => {
      if (svg.current !== null) drawPose(svg.current, pose);
    },
  }));
  const strokes: [string, Stroke][] = [
    ["left", AT_REST.left],
    ...AT_REST.bars.map((stroke, i): [string, Stroke] => [`bar-${String(i)}`, stroke]),
  ];
  const bars = strokes.slice(1);
  return (
    <svg ref={svg} viewBox="0 0 1024 1024" aria-hidden className={className}>
      <defs>
        <TileDefs id={id} />
        {strokes.map(([part, stroke]) => (
          <LineGradient key={part} part={part} id={id} stroke={stroke} />
        ))}
      </defs>
      <rect width="1024" height="1024" rx="232" fill={`url(#${id}-tile)`} />
      <ellipse
        cx="512"
        cy="760"
        rx="420"
        ry="300"
        fill={`url(#${id}-glow)`}
        opacity={AT_REST.glow}
      />
      <Line part="left" id={id} stroke={AT_REST.left} />
      <g filter={`url(#${id}-shadow)`}>
        {/* Lie under the last bar, and would only thicken its edge, while it is the arm. */}
        <g data-part="split" display="none">
          {bars.slice(0, -1).map(([part, stroke]) => (
            <Line key={part} part={part} id={id} stroke={stroke} />
          ))}
        </g>
        {bars.slice(-1).map(([part, stroke]) => (
          <Line key={part} part={part} id={id} stroke={stroke} />
        ))}
      </g>
      <rect
        x="3"
        y="3"
        width="1018"
        height="1018"
        rx="229"
        fill="none"
        stroke={`url(#${id}-rim)`}
        strokeWidth="6"
      />
    </svg>
  );
}
