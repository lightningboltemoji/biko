// apple/scripts/make-icon.py draws favicon.svg from the same geometry on the
// same 1024 grid, and the app icon from it with a heavier ※, so a change here
// belongs there too.

import { useId } from "react";

const SEAL = "#d43d27";
const CREAM = "#f4eee3";
const AMBER = "#f5b544";
const CROSS = "M367 367L657 657M657 367L367 657";
const DOTS = [
  [512, 396],
  [628, 512],
  [512, 628],
  [396, 512],
] as const;

function dots(fill: string) {
  return DOTS.map(([cx, cy]) => <circle key={`${cx},${cy}`} cx={cx} cy={cy} r={37} fill={fill} />);
}

/** The mark in colour, or with `mono` the ※ cut out of a disc in currentColor. */
export function Mark({
  size = 36,
  mono = false,
  className,
}: {
  size?: number;
  mono?: boolean;
  className?: string;
}) {
  const id = useId();
  return (
    <svg
      className={`shrink-0 ${className ?? ""}`}
      width={size}
      height={size}
      viewBox="212 212 600 600"
      aria-hidden="true"
    >
      {mono ? (
        <>
          <mask id={id}>
            <circle cx={512} cy={512} r={300} fill="#fff" />
            <path d={CROSS} fill="none" stroke="#000" strokeWidth={46} strokeLinecap="round" />
            {dots("#000")}
          </mask>
          <circle cx={512} cy={512} r={300} fill="currentColor" mask={`url(#${id})`} />
        </>
      ) : (
        <>
          <circle cx={512} cy={512} r={300} fill={SEAL} />
          <path d={CROSS} fill="none" stroke={CREAM} strokeWidth={46} strokeLinecap="round" />
          {dots(AMBER)}
        </>
      )}
    </svg>
  );
}
