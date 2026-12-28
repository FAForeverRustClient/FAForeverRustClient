// A map picture clipped to the map's playable bounds.
//
// `clip-path` cuts away everything outside its inset, the element's own
// border, shadow and rounded corners with it. So a clipped picture moves into
// a frame that takes its class (size, border, shadow, corners) and the clip
// applies to the picture inside alone. An unclipped picture is the plain
// `<img>` it always was, for the call site's own CSS to style.

import type { ImgHTMLAttributes } from "react";
import type { PlayableBoundsImgProps } from "../playableBounds";
import { regional } from "../region";
import { RecoverableImage } from "./RecoverableImage";
import "./playable-bounds-image.css";

type Props = Omit<ImgHTMLAttributes<HTMLImageElement>, "src" | "hidden"> & {
  src: string;
  /** From `playableBoundsImgProps` (or `playableBoundsClipProps`). */
  clip: PlayableBoundsImgProps;
  /** Hide the picture once it fails to load, as `RecoverableImage` does. */
  whenBroken?: "keep-space" | "remove";
};

export function PlayableBoundsImage({ clip, className, whenBroken, ...img }: Props) {
  const picture = (props: Omit<Props, "clip">) =>
    whenBroken
      ? <RecoverableImage {...props} whenBroken={whenBroken} />
      : <img {...props} src={regional(props.src)} />;
  if (!clip.style) return picture({ ...img, className });
  return (
    <span className={className ? `${className} playable-bounds-frame` : "playable-bounds-frame"}>
      {picture({ ...img, ...clip, className: "playable-bounds-image" })}
    </span>
  );
}
