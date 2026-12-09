package com.example;

import java.text.SimpleDateFormat;
import java.time.format.DateTimeFormatter;

class InvoiceService {
    static final DateTimeFormatter INVOICE_DATE = DateTimeFormatter.ofPattern("YYYY-MM-dd");
    static final String AUDIT_STAMP = "yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z'";

    String audit(java.util.Date d) {
        return new SimpleDateFormat(AUDIT_STAMP).format(d);
    }
}
