import { detectCommunities } from "./graphcommunities";
import type { CommunityRequest } from "./graphcommunities";

self.onmessage = ({ data }: MessageEvent<CommunityRequest>) => {
  const result = detectCommunities(data);
  self.postMessage(result, { transfer: [result.membership.buffer] });
};
