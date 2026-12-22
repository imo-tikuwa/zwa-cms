import { Badge, Tooltip } from "@mantine/core";
import { POST_STATE_LABELS, PostState } from "../lib/publishStatus";

const LOOKS: Record<PostState, { variant: string; color?: string }> = {
  draft: { variant: "outline", color: "gray" },
  scheduled: { variant: "light", color: "blue" },
  pending: { variant: "outline" },
  live: { variant: "light", color: "green" },
};

/** 下書き / 予約 / 未反映 / 公開中, with what it means on hover. */
export function PostStateBadge({
  state,
  className,
}: {
  state: PostState;
  className?: string;
}) {
  const { label, hint } = POST_STATE_LABELS[state];
  return (
    <Tooltip label={hint}>
      <Badge {...LOOKS[state]} className={className} style={{ flexShrink: 0 }}>
        {label}
      </Badge>
    </Tooltip>
  );
}
