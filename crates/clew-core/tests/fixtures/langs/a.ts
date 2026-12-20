import { Store, type Row } from "./store";
import type { Order } from "./model";

export interface Priced {
  price(): number;
  name?: string;
}

export type Id = string | number;

export enum Kind {
  One,
  Two,
}

export abstract class Cart<T extends Order> extends Store implements Priced {
  private items: T[] = [];

  constructor(readonly id: Id) {
    super();
  }

  price(): number {
    return this.items.reduce((sum, item) => sum + cents(item), 0);
  }
}

const cents = (order: Order): number => order.cents;

export function open(id: Id): Promise<Row>;
export function open(id: Id, kind?: Kind): Promise<Row> {
  return new Store().read(id, kind);
}
