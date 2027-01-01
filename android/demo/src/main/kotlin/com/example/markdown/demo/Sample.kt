package com.example.markdown.demo

/** How many characters a text gets at a time while it arrives in pieces. */
internal const val PIECE_LENGTH = 6

/** The milliseconds between two pieces. */
internal const val PIECE_INTERVAL = 30L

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
            println("Next stop: ${'$'}stop, and this line is so long that it scrolls")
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

        #### How long a trip takes

        A train at the speed \(v\) needs \(t = \frac{s}{v}\) for the distance \(s\). It loses more time when it has to brake, stop for \(w\) minutes and speed up again.

        \[
        t = \frac{s}{v} + \frac{v}{2} \left( \frac{1}{a} + \frac{1}{b} \right) + w
        \]

        A trip with several parts takes the sum of their times.

        \[
        T = \frac{s_1}{v_1} + \frac{s_2}{v_2} + \frac{s_3}{v_3} + \frac{s_4}{v_4} + \frac{s_5}{v_5} + \frac{s_6}{v_6} + \frac{s_7}{v_7} + \frac{s_8}{v_8} + \frac{s_9}{v_9} + \frac{s_{10}}{v_{10}} + \frac{s_{11}}{v_{11}}
        \]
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

        #### كم تستغرق الرحلة

        يحتاج قطار سرعته \(v\) إلى الزمن \(t = \frac{s}{v}\) ليقطع المسافة \(s\).

        \[
        t = \frac{s}{v} + \frac{v}{2} \left( \frac{1}{a} + \frac{1}{b} \right) + w
        \]

        وتستغرق الرحلة مجموع أزمنة أجزائها.

        \[
        T = \frac{s_1}{v_1} + \frac{s_2}{v_2} + \frac{s_3}{v_3} + \frac{s_4}{v_4} + \frac{s_5}{v_5} + \frac{s_6}{v_6} + \frac{s_7}{v_7} + \frac{s_8}{v_8} + \frac{s_9}{v_9} + \frac{s_{10}}{v_{10}} + \frac{s_{11}}{v_{11}}
        \]
        """.trimIndent(),
    ),
    IMAGES(
        """
        # A walk to the ridge

        The path starts in a **pine forest** ![pine tree](demo:🌲) and climbs for an hour. Look for the yellow signs ![arrow](demo:➡️) at each fork.

        ![The ridge above the forest](demo:ridge?3x2)

        ## On the way

        - After two kilometers, the path crosses a stream.

          ![A bridge over the stream](demo:stream?2x1)

        - A hut sells tea ![cup of tea](demo:🍵) on weekends.

        A tap on the map opens it in the browser. A tap on any other picture shows its words.

        [![Map of the valley](demo:valley?2x1)](https://example.com/map)

        The next picture does not load, so its words show in its place.

        ![The lake under ice](lake.jpg)

        The text learns the size of the last two only when they are there. One is small and one is as tall as a phone.

        ![The hut](demo:hut#240x160)

        ![The view from the summit](demo:summit#1080x2340)

        Take a jacket ![jacket](demo:🧥) even in July.

        ## The paths

        | Path | State | Signs | Water | Hut |
        | --- | --- | --- | --- | --- |
        | Ridge | ![open](demo:badge-open) | ![2 signs missing](demo:badge-2_signs_missing) | ![3 springs](demo:badge-3_springs) | ![open on weekends](demo:badge-open_on_weekends) |
        | Stream | ![closed](demo:badge-closed) | ![new signs](demo:badge-new_signs) | ![1 spring](demo:badge-1_spring) | [![closed until May](demo:badge-closed_until_May)](https://example.com/hut) |
        | Lake ![ice](demo:❄️) | ![open](demo:badge-open) | ![all signs](demo:badge-all_signs) | ![no water](lake.jpg) | none |

        | Look for | What it means |
        | --- | --- |
        | ![A tree](demo:🌲) | The path goes through the forest. |
        | ![A goat](demo:🐐) | Goats graze here from June to September. Keep your dog on a leash, close each gate behind you and walk around the herd, never through it. |

        | In the morning | In the evening |
        | --- | --- |
        | ![The summit at sunrise](demo:sunrise#1080x2340) | ![The summit at sunset](demo:dusk#1080x2340) |
        | The view at six | The view at nine |
        """.trimIndent(),
    ),
    CHARTS(
        """
        # How we travel

        An app can draw a block of code with a view of its own, such as a chart. A long one has a button for the rest of its bars, and the text below moves down.

        ```chart
        Train: 48
        Bus: 27
        Bicycle: 18
        On foot: 12
        Ferry: 6
        Cable car: 3
        ```

        The [survey](https://example.com/survey) asked people in the spring.

        - In the morning, more people take the train.

          ```chart
          Train: 61
          Bus: 20
          ```

        - In the evening, they go home on foot.

        > The hills are the reason why few people ride.
        >
        > ```chart
        > Hills: 9
        > Rain: 4
        > ```

        كيف يسافر الناس في القاهرة؟

        ```chart
        المترو: 52
        الحافلة: 31
        سيرًا على الأقدام: 17
        ```

        A log shows each line as it arrives.

        ```log
        09:41:00 Read 4 files
        09:41:02 Found 1,204 answers
        09:41:03 Left out 17 without a town
        09:41:05 Counted the trains
        09:41:06 Counted the buses
        09:41:08 Drew 4 charts
        09:41:09 Done
        ```

        Any other code stays as it is.

        ```kotlin
        val trips = listOf("Train", "Bus", "Bicycle")
        ```
        """.trimIndent(),
    ),
}
