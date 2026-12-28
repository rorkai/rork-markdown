package com.example.markdown.demo

/** The texts of the demo. */
internal enum class Sample(val text: String) {
    ENGLISH(
        """
        # Three days in Kyoto

        The first train leaves at **9:40** from platform *seven*, not ~~six~~. It runs every day.

        Read the [timetable](https://example.com/timetable), or run `trip --today` for the plan 🚆.

        ## What to pack

        - A light jacket
        - Good shoes
          - One pair for the hills
          - One pair for the evening
            - Not the red ones
        - A map

        ### Before you leave

        - [x] Book the hotel
        - [ ] Water the plants

        1. Lock the door.
        2. Turn off the heating.
        3. Take the bus to the station, which stops at the corner every ten minutes until midnight.

        > The best time to see the garden is early in the morning.
        >
        > > Bring breakfast.
        >
        > It opens at six.

        ---

        #### A small program

        ```kotlin
        val stops = listOf("Kyoto", "Nara", "Osaka")
        for (stop in stops) {
            println("Next stop: ${'$'}stop, and this line is so long that it wraps")
        }
        ```

        - A list can hold code.

          ```sh
          trip --from Kyoto --to Nara
          ```

        | Day | Place | Time |
        | --- | --- | --- |
        | 1 | The old town with its narrow streets | 9:40 |
        | 2 | Nara | 8:15 |

        #### Trains back to Osaka

        | Train | Platform | Leaves Kyoto | Arrives in Osaka | What to know |
        | --- | :---: | ---: | ---: | --- |
        | Rapid | 5 | 17:05 | 17:34 | It stops at every [large station](https://example.com/stations), so it is full after work. |
        | Express | 2 | 18:20 | 18:48 | Seats need a reservation. |
        | Local | 7 | 19:10 | 20:02 | It runs until midnight. |
        """.trimIndent(),
    ),
    ARABIC(
        """
        # ثلاثة أيام في القاهرة

        يغادر القطار الأول في الساعة **9:40** من الرصيف *السابع*، ويمر عبر الجيزة كل يوم.

        اقرأ [جدول المواعيد](https://example.com/timetable)، أو شغّل `trip --today` لترى الخطة.

        ## ماذا تأخذ معك

        - سترة خفيفة
        - حذاء مريح
          - واحد للمشي الطويل
          - وآخر للمساء
        - خريطة المدينة

        ### قبل أن تغادر

        - [x] احجز الفندق
        - [ ] اسقِ النباتات

        1. أغلق الباب.
        2. أطفئ التدفئة.

        > أفضل وقت لزيارة الحديقة هو الصباح الباكر.
        >
        > تفتح في السادسة.

        ```kotlin
        println("Next stop: Giza")
        ```

        | اليوم | المكان | الوقت |
        | --- | --- | --- |
        | 1 | المدينة القديمة | 9:40 |
        | 2 | الجيزة | 8:15 |

        #### قطارات العودة

        | القطار | الرصيف | المغادرة من الجيزة | الوصول إلى القاهرة | ملاحظات |
        | --- | :---: | --- | --- | --- |
        | السريع | 5 | 17:05 | 17:34 | يتوقف في كل [المحطات الكبيرة](https://example.com/stations)، ولذلك يزدحم بعد العمل. |
        | المكيف | 2 | 18:20 | 18:48 | يحتاج إلى حجز مسبق. |
        | المحلي | 7 | 19:10 | 20:02 | يعمل حتى منتصف الليل. |
        """.trimIndent(),
    ),
}
