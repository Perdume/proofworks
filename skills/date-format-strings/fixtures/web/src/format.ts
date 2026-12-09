import { format } from "date-fns";

export const stamp = (d: Date) => format(d, "yyyy-MM-dd'T'HH:mm:ss.SSSXXX");
export const day = (d: Date) => format(d, "yyyy-MM-dd");
