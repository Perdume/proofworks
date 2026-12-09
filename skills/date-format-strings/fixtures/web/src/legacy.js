import moment from "moment";

export const shortDate = (d) => moment(d).format("YYYY-MM-DD hh:mm");
