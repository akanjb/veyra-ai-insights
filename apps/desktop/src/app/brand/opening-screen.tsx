import { useLayoutEffect, useRef } from "react";

import { brandMarkPlace } from "./brand";
import { LogoMark, type LogoHandle } from "./logo-mark";
import { OPENING_TIMELINE, openingAt, poseAt } from "./logo-motion";
import { play } from "./play";

/** The logo's largest size, and its share of a small window. */
const SIZE = 280;
const SHARE = 0.45;
/** How far down the window the logo's centre is. */
const CENTRE = 0.45;
/** How far the name rises while it appears. */
const RISE = 14;

const lerp = (from: number, to: number, p: number) => from + (to - from) * p;

/**
 * The large opening screen of the first start: the logo moves in the centre of the window,
 * then settles into the sidebar. The dashboard loads and opens below it, so it never adds to
 * the wait, and a click or a key press skips it.
 */
export function OpeningScreen({ onEnd }: { onEnd: () => void }) {
  const veil = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  const name = useRef<HTMLParagraphElement>(null);
  const logo = useRef<LogoHandle>(null);

  useLayoutEffect(() => {
    const draw = (t: number) => {
      if (veil.current === null || mark.current === null || name.current === null) return;
      logo.current?.draw(poseAt(t));
      const pose = openingAt(t);
      const full = Math.min(SIZE, SHARE * Math.min(window.innerWidth, window.innerHeight));
      const [x, y] = [window.innerWidth / 2, window.innerHeight * CENTRE];
      const size = full * lerp(0.9, 1, pose.enter);
      const from = { size, left: x - size / 2, top: y - size / 2 };
      const place = pose.flight > 0 ? brandMarkPlace() : null;
      // Without a sidebar to settle into, the logo fades with the screen.
      const to = place === null ? from : { size: place.width, left: place.left, top: place.top };
      const at = (key: "size" | "left" | "top") => lerp(from[key], to[key], pose.flight);

      const { style } = mark.current;
      style.width = style.height = `${String(at("size"))}px`;
      style.transform = `translate(${String(at("left"))}px, ${String(at("top"))}px)`;
      style.opacity = String(pose.enter * (place === null ? 1 - pose.flight : 1));
      const below = y + full / 2 + (1 - pose.name) * RISE;
      name.current.style.transform = `translateY(${String(below)}px)`;
      name.current.style.opacity = String(pose.name);
      veil.current.style.opacity = String(1 - pose.flight);
    };
    // Styles that wait for the opening screen look for this (global.css).
    const root = document.documentElement;
    root.dataset["opening"] = "";
    const stop = play(OPENING_TIMELINE, draw, onEnd);
    window.addEventListener("pointerdown", onEnd);
    window.addEventListener("keydown", onEnd);
    return () => {
      stop();
      window.removeEventListener("pointerdown", onEnd);
      window.removeEventListener("keydown", onEnd);
      delete root.dataset["opening"];
    };
  }, [onEnd]);

  return (
    <div aria-hidden className="fixed inset-0 z-50 overflow-hidden select-none">
      <div ref={veil} className="absolute inset-0 bg-bg" />
      <div ref={mark} className="absolute top-0 left-0">
        <LogoMark ref={logo} className="size-full" />
      </div>
      <p
        ref={name}
        className="absolute inset-x-0 top-0 pt-5 text-center text-[43px] leading-none font-bold tracking-tight"
      >
        Veyra
      </p>
    </div>
  );
}
