import org.springframework.scheduling.annotation.Scheduled;

class Jobs {
    @Scheduled(cron = "0 0 9 * * MON-FRI", zone = "Asia/Seoul")
    void morning() {}
}
