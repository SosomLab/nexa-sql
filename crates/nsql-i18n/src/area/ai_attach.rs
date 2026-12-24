//! AI 첨부 이미지의 용량 맞추기 · 거절된 첨부 걷어내기(T-581 · 사용자 12-25).

crate::area_msgs! {
    /// AI 첨부 이미지 용량 · 거절 뒤 이력 정리.
    AiAttachMsg: 15 {
        ImageTooBig => [
            "Image is too large to send ({0} MB; limit {1} MB). Reduce it or save it as PNG, then attach it again.",
            "이미지가 너무 커서 보낼 수 없습니다({0} MB · 상한 {1} MB). 줄이거나 PNG로 저장한 뒤 다시 첨부하세요."
        ],
        ImageShrunk => [
            "Attached - image reduced to {0}×{1} to fit the size limit",
            "첨부됨 - 용량 상한에 맞춰 이미지를 {0}×{1}로 줄였습니다"
        ],
        MediaDropped => [
            "The attachments of that request ({0}) were removed from the conversation, so the next request is not rejected for the same reason. Attach a smaller file if you still need it.",
            "그 요청의 첨부({0}개)를 대화에서 걷어냈습니다. 다음 요청이 같은 이유로 거절되지 않습니다. 아직 필요하면 더 작은 파일로 다시 첨부하세요."
        ],
    }
}
