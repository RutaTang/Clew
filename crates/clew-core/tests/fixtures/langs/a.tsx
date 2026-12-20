import React, { memo, useCallback } from "react";
import { format } from "./format";

export interface Props {
  name: string;
  onPick?(name: string): void;
}

export const Row = memo(({ name }: Props) => <li>{format(name)}</li>);

export default function App(props: Props) {
  const pick = useCallback((name: string) => props.onPick?.(name), [props]);
  return (
    <ul onClick={() => pick(props.name)}>
      <Row name={props.name} />
    </ul>
  );
}
