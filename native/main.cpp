// SPDX-License-Identifier: GPL-3.0-or-later
#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QQuickStyle>
#include <QProcess>
#include <QTimer>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QRegularExpression>
#include <QFileInfo>
#include <QDir>
#include <QDebug>
#include <QSet>
#include <memory>
#include <algorithm>
#include <QImage>
#include <QFile>
#include <QUrl>
#include <QUuid>
#include <QElapsedTimer>
#include <QTemporaryDir>
#include <QQuickItem>
#include <QKeyEvent>

class Browser final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList entries READ entries NOTIFY changed)
    Q_PROPERTY(QString location READ location NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QVariantMap details READ details NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool canBack READ canBack NOTIFY changed)
    Q_PROPERTY(bool canForward READ canForward NOTIFY changed)
    Q_PROPERTY(bool canUp READ canUp NOTIFY changed)
    Q_PROPERTY(QString sessionState READ sessionState NOTIFY changed)
    Q_PROPERTY(QString chosenFolder READ chosenFolder NOTIFY changed)
    Q_PROPERTY(QStringList selectedIds READ selectedIds NOTIFY selectionChanged)
    Q_PROPERTY(QString selectionSummary READ selectionSummary NOTIFY selectionChanged)
    Q_PROPERTY(QString sortMode READ sortMode NOTIFY changed)
    Q_PROPERTY(int cursorIndex READ cursorIndex NOTIFY selectionChanged)
    Q_PROPERTY(QStringList tabTitles READ tabTitles NOTIFY changed)
    Q_PROPERTY(int activeTab READ activeTab NOTIFY changed)
    Q_PROPERTY(int tabCount READ tabCount NOTIFY changed)
public:
    explicit Browser(QObject *parent=nullptr):QObject(parent) {
        process.setProgram(QCoreApplication::applicationDirPath()+"/native_preview");
        process.setProcessChannelMode(QProcess::SeparateChannels);
        timer.setSingleShot(true); timer.setInterval(5000);
        connect(&timer,&QTimer::timeout,this,[this]{ failed=true; process.kill(); });
        connect(&process,&QProcess::readyReadStandardOutput,this,[this]{ collect(); });
        connect(&process,&QProcess::readyReadStandardError,this,[this]{ process.readAllStandardError(); });
        connect(&process,&QProcess::started,this,[this]{
            if(process.write(request)!=request.size()){failed=true;process.kill();}
            process.closeWriteChannel();
        });
        connect(&process,&QProcess::errorOccurred,this,[this](QProcess::ProcessError e){
            if(e==QProcess::FailedToStart) complete(false);
        });
        connect(&process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this](int code,QProcess::ExitStatus exit){
            collect(); complete(!failed&&code==0&&exit==QProcess::NormalExit);
        });
        local.setProgram(QCoreApplication::applicationDirPath()+"/native_session");
        local.setProcessChannelMode(QProcess::SeparateChannels);
        localDeadline.setSingleShot(true);localDeadline.setInterval(5000);
        consentDeadline.setSingleShot(true);consentDeadline.setInterval(60000);
        expiry.setSingleShot(true);expiry.setInterval(30*60*1000);
        connect(&localDeadline,&QTimer::timeout,this,[this]{closeLocal("Local session timed out");});
        connect(&consentDeadline,&QTimer::timeout,this,[this]{closeLocal("Folder approval expired");});
        connect(&expiry,&QTimer::timeout,this,[this]{closeLocal("Folder access expired");});
        connect(&local,&QProcess::started,this,[this]{
            if(state!="preparing"){local.kill();return;}
            localWrite("PREPARE "+label.toLatin1()+" "+folderBytes.toHex());
        });
        connect(&local,&QProcess::readyReadStandardOutput,this,[this]{receiveLocal();});
        connect(&local,&QProcess::readyReadStandardError,this,[this]{local.readAllStandardError();});
        connect(&local,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){
            if(state!="closed"&&state!="sample")closeLocal("Local session unavailable");
        });
        connect(&local,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this](int,QProcess::ExitStatus){
            if(state!="closed"&&state!="sample")closeLocal("Local session ended");
            emit changed();
        });
    }
    ~Browser() override { if(local.state()!=QProcess::NotRunning){local.kill();local.waitForFinished(1000);} if(process.state()!=QProcess::NotRunning){process.kill();process.waitForFinished(1000);} }
    QVariantList entries() const{return rows;}
    QString location()const{return current=="2e"?(state=="active"?"Selected folder":state=="sample"?"Home":"No folder selected"):display(current);}
    QString status()const{return message;}
    QVariantMap details()const{return info;}
    bool busy()const{return running;}
    bool canBack()const{return cursor>0;}
    bool canForward()const{return cursor+1<history.size();}
    bool canUp()const{return current!="2e";}
    QString sessionState()const{return state;}
    QString chosenFolder()const{return folderLabel;}
    QStringList selectedIds()const{return checked.values();}
    static bool selectionArithmeticCheck(){return addDecimal("18446744073709551615","18446744073709551615")=="36893488147419103230"&&addDecimal("0","0")=="0";}
    QString sortMode()const{return ordering;}
    QString selectionSummary()const{
        QString total="0";int unknown=0,count=0;
        for(const auto &row:rows){
            const auto e=row.toMap();
            if(!checked.contains(e.value("id").toString()))continue;
            ++count;
            if(e.value("kind")!="file"){++unknown;continue;}
            total=addDecimal(total,e.value("size").toString().chopped(2));
        }
        if(!count)return {};
        return QString::number(count)+" selected · "+total+" B known"+(unknown?" · "+QString::number(unknown)+" unknown sizes":"");
    }
    int cursorIndex()const{return indexOf(cursorId);}
    int activeTab()const{return tabIndex;}
    int tabCount()const{return tabs.size();}
    QStringList tabTitles()const{
        QStringList result;
        for(int i=0;i<tabs.size();++i){
            const auto path=i==tabIndex?current:tabs.at(i).path;
            result.append(path=="2e"?(state=="active"?"Selected folder":state=="sample"?"Home":"No folder"):display(path).section('/',-1));
        }
        return result;
    }
    Q_INVOKABLE void newTab(){
        if(!canChangeTab()||tabs.size()>=8)return;
        saveTab();
        tabs.append(Tab{current,QStringList{current},0,ordering});
        tabIndex=tabs.size()-1;
        loadTab();
    }
    Q_INVOKABLE void switchTab(int index){
        if(!canChangeTab()||index<0||index>=tabs.size()||index==tabIndex)return;
        saveTab();tabIndex=index;loadTab();
    }
    Q_INVOKABLE void closeTab(){
        if(!canChangeTab()||tabs.size()<=1)return;
        tabs.removeAt(tabIndex);
        tabIndex=std::min(tabIndex,int(tabs.size())-1);
        loadTab();
    }
    Q_INVOKABLE void stepCursor(int delta,bool extend){
        if(!canSelect()||rows.isEmpty()||delta==0||delta>64||delta< -64)return;
        const int old=cursorIndex();
        moveCursor(old<0?(delta<0?int(rows.size())-1:0):std::clamp(old+delta,0,int(rows.size())-1),extend);
    }
    Q_INVOKABLE void moveCursor(int index,bool extend){
        if(!canSelect()||index<0||index>=rows.size())return;
        const QString next=idAt(index);
        if(extend){
            if(indexOf(anchorId)<0)anchorId=cursorIndex()>=0?cursorId:next;
            const int start=indexOf(anchorId);
            checked.clear();
            for(int i=std::min(start,index);i<=std::max(start,index);++i)checked.insert(idAt(i));
        }else anchorId=next;
        cursorId=next;emit selectionChanged();
    }
    Q_INVOKABLE void toggleCursor(){
        if(canSelect()&&cursorIndex()>=0)select(cursorId,!checked.contains(cursorId));
    }
    Q_INVOKABLE void openCursor(){if(canSelect()&&cursorIndex()>=0)open(cursorIndex());}
    Q_INVOKABLE void inspectCursor(){if(canSelect()&&cursorIndex()>=0)inspect(cursorIndex());}
    Q_INVOKABLE void select(const QString &id,bool enabled){
        if(!canSelect()||indexOf(id)<0)return;
        cursorId=id;anchorId=id;
        if(enabled)checked.insert(id);else checked.remove(id);
        emit selectionChanged();
    }
    Q_INVOKABLE void selectShown(){
        if(running||!browsing())return;
        for(const auto &row:rows)checked.insert(row.toMap().value("id").toString());
        emit selectionChanged();
    }
    Q_INVOKABLE void clearSelection(){checked.clear();anchorId=cursorId;emit selectionChanged();}
    Q_INVOKABLE void sort(const QString &mode){
        if(running||!browsing()||!QStringList{"name","size","type"}.contains(mode)||mode==ordering)return;
        ordering=mode;sortRows();anchorId=cursorId;emit changed();emit selectionChanged();
    }
    Q_INVOKABLE void prepareFolder(const QUrl &url){
        if(running||local.state()!=QProcess::NotRunning||!url.isLocalFile()||!url.host().isEmpty())return;
        const QString path=url.toLocalFile();const QByteArray raw=QFile::encodeName(path);
        if(raw.isEmpty()||raw.size()>4096||raw.contains('\0')||QFile::decodeName(raw)!=path){message="Folder path cannot be represented safely";emit changed();return;}
        closeLocal("Preparing folder");
        state="preparing";running=true;folderBytes=raw;folderLabel=display(QString::fromLatin1(raw.toHex()));
        label=QUuid::createUuid().toString(QUuid::Id128);localBuffer.clear();
        message="Preparing folder without granting access";emit changed();
        localDeadline.start();local.start();
    }
    Q_INVOKABLE void approveFolder(){
        if(state!="prepared"||local.state()!=QProcess::Running)return;
        consentDeadline.stop();state="approving";running=true;approvalClock.start();expiry.start();
        message="Approving read-only folder session";emit changed();localWrite("APPROVE");
    }
    Q_INVOKABLE void revokeFolder(){if(state!="sample")closeLocal("Folder access closed");}
    Q_INVOKABLE void sampleMode(){
        if(state=="sample"||local.state()!=QProcess::NotRunning)return;
        clearNavigation();state="sample";message="Sample storage";list();
    }
    Q_INVOKABLE void home(){navigate("2e");}
    Q_INVOKABLE void place(const QString &name){if(state=="sample"&&QStringList{"Documents","Pictures","Downloads","Projects","Empty"}.contains(name))navigate(QString::fromLatin1(name.toUtf8().toHex()));}
    Q_INVOKABLE void back(){if(!running&&canBack()){current=history[--cursor];list();}}
    Q_INVOKABLE void forward(){if(!running&&canForward()){current=history[++cursor];list();}}
    Q_INVOKABLE void up(){if(running)return;QString p=current;for(int i=p.size()-2;i>=0;i-=2)if(p.mid(i,2)=="2f"){navigate(p.left(i));return;}navigate("2e");}
    Q_INVOKABLE void refresh(){if(!running)list();}
    Q_INVOKABLE void search(const QString &q){if(running)return; if(q.isEmpty()){list();return;} if(q.contains(QChar(0))||q.toUtf8().size()>1024){message="Invalid search";emit changed();return;} send("search",current,q);}
    Q_INVOKABLE void open(int i){if(running||i<0||i>=rows.size())return;auto e=rows[i].toMap();if(e.value("kind")=="directory")navigate(e.value("id").toString());else inspect(i);}
    Q_INVOKABLE void inspect(int i){if(!running&&i>=0&&i<rows.size())send("inspect",rows[i].toMap().value("id").toString());}
    Q_INVOKABLE void closeDetails(){info.clear();emit changed();}
signals:
    void changed();
    void finished();
    void selectionChanged();
    void tabChanged();
private:
    QProcess process,local; QTimer timer,localDeadline,consentDeadline,expiry; QByteArray output,request,localBuffer,folderBytes;
    QElapsedTimer approvalClock;
    QString state="sample",folderLabel,label,ordering="name";
    struct Tab {QString path="2e";QStringList history{"2e"};qsizetype cursor=0;QString order="name";};
    QList<Tab> tabs{Tab{}};
    int tabIndex=0;
    bool canChangeTab(){
        if(!canSelect())return false;
        if(state=="active"&&(!approvalClock.isValid()||approvalClock.elapsed()>=30*60*1000)){closeLocal("Folder access expired");return false;}
        return true;
    }
    void saveTab(){tabs[tabIndex]=Tab{current,history,cursor,ordering};}
    void loadTab(){
        const auto tab=tabs.at(tabIndex);
        current=tab.path;history=tab.history;cursor=tab.cursor;ordering=tab.order;
        rows.clear();info.clear();resetSelection();
        emit tabChanged();
        list();
    }
    QSet<QString> checked;
    QString cursorId,anchorId;
    QString idAt(int i)const{return i>=0&&i<rows.size()?rows[i].toMap().value("id").toString():QString{};}
    int indexOf(const QString &id)const{
        if(id.isEmpty())return -1;
        for(int i=0;i<rows.size();++i)if(idAt(i)==id)return i;
        return -1;
    }
    bool canSelect()const{return !running&&browsing();}
    void resetSelection(){checked.clear();cursorId.clear();anchorId.clear();emit selectionChanged();}
    bool browsing()const{return state=="sample"||state=="active";}
    // At most 64 uint64 values. Decimal addition preserves totals beyond uint64.
    static QString addDecimal(const QString &a,const QString &b){
        QString result;int carry=0;qsizetype i=a.size(),j=b.size();
        while(i||j||carry){
            int sum=carry;
            if(i)sum+=a.at(--i).digitValue();
            if(j)sum+=b.at(--j).digitValue();
            result.prepend(QChar('0'+sum%10));carry=sum/10;
        }
        return result;
    }
    void sortRows(){
        std::sort(rows.begin(),rows.end(),[this](const QVariant &a,const QVariant &b){
            const auto x=a.toMap(),y=b.toMap();
            const auto xk=x.value("kind").toString(),yk=y.value("kind").toString();
            if((xk=="directory")!=(yk=="directory"))return xk=="directory";
            if(ordering=="type"&&xk!=yk)return xk<yk;
            if(ordering=="size"){
                if((xk=="file")!=(yk=="file"))return xk=="file";
                if(xk=="file"&&yk=="file"){
                    const auto xb=x.value("size").toString().chopped(2).toULongLong();
                    const auto yb=y.value("size").toString().chopped(2).toULongLong();
                    if(xb!=yb)return xb>yb;
                }
            }
            const int cmp=QString::compare(x.value("name").toString(),y.value("name").toString(),Qt::CaseInsensitive);
            return cmp==0?x.value("id").toString()<y.value("id").toString():cmp<0;
        });
    }
    void clearNavigation(){
        rows.clear();info.clear();current="2e";history=QStringList{"2e"};cursor=0;ordering="name";
        tabs=QList<Tab>{Tab{}};tabIndex=0;resetSelection();output.clear();request.clear();emit tabChanged();
    }
    void closeLocal(const QString &reason){
        state="closed";running=false;localDeadline.stop();consentDeadline.stop();expiry.stop();
        clearNavigation();localBuffer.clear();folderBytes.clear();folderLabel.clear();label.clear();
        message=reason;
        if(local.state()!=QProcess::NotRunning)local.kill();
        emit changed();
    }
    void localWrite(const QByteArray &frame){
        if(local.state()!=QProcess::Running||frame.contains('\n')||frame.size()>16392){closeLocal("Invalid local session frame");return;}
        localDeadline.start();
        const QByteArray bytes=frame+"\n";
        if(local.write(bytes)!=bytes.size())closeLocal("Local session write failed");
    }
    void receiveLocal(){
        const auto chunk=local.readAllStandardOutput();
        if(state=="closed"||state=="sample")return;
        if(localBuffer.size()+chunk.size()>1048577){closeLocal("Local response too large");return;}
        localBuffer+=chunk;
        const auto end=localBuffer.indexOf('\n');
        if(end<0)return;
        if(end!=localBuffer.size()-1||!running){closeLocal("Unexpected local response");return;}
        const QByteArray body=localBuffer.left(end);localBuffer.clear();localDeadline.stop();
        if(state=="preparing"&&body==R"({"session":"prepared"})"){
            state="prepared";running=false;message="Review folder access before approval";consentDeadline.start();emit changed();return;
        }
        if(state=="approving"&&body==R"({"session":"approved"})"){
            state="active";running=false;folderBytes.clear();list();return;
        }
        if(state!="active"||!approvalClock.isValid()||approvalClock.elapsed()>=30*60*1000){closeLocal("Folder session refused or expired");return;}
        const auto parsed=QJsonDocument::fromJson(body);
        if(!parsed.isObject()||parsed.object().contains("session")||parsed.object().value("code")=="denied"){closeLocal("Folder session denied or expired");return;}
        output=body;complete(true);
    }
    bool running=false,failed=false; QString operation,target,current="2e",message="Ready";
    QStringList history{"2e"}; qsizetype cursor=0; QVariantList rows; QVariantMap info;
    static bool validPath(const QString &s){
        if(s.size()<2||s.size()>8192||s.size()%2||s.contains(QRegularExpression("[^0-9a-f]")))return false;
        if(s=="2e")return true;
        auto raw=QByteArray::fromHex(s.toLatin1());
        for(auto part:raw.split('/'))if(part.isEmpty()||part=="."||part==".."||part.contains('\0'))return false;
        return true;
    }
    static QString display(const QString &s){
        const auto raw=QByteArray::fromHex(s.toLatin1());
        const QString decoded=QString::fromUtf8(raw);
        if(decoded.toUtf8()!=raw){QString out;for(unsigned char b:raw){if(b>=32&&b<=126&&b!=92)out+=QChar(b);else out+=QString("\\x%1").arg(b,2,16,QChar('0'));}return out;}
        QString out;
        for(const auto cp:decoded.toUcs4()){
            const auto cat=QChar::category(cp);
            if(cp==92)out+="\\\\";
            else if(cat==QChar::Other_Control||cat==QChar::Other_Format||cat==QChar::Separator_Line||cat==QChar::Separator_Paragraph)out+=QString("\\u{%1}").arg(static_cast<unsigned int>(cp),0,16);
            else {const char32_t scalar=static_cast<char32_t>(cp);out+=QString::fromUcs4(&scalar,1);}
        }
        return out;
    }
    static QVariantMap entry(const QJsonValue &value){
        if(!value.isObject())return {};
        auto e=value.toObject();auto id=e.value("path_hex").toString(),kind=e.value("kind").toString();
        if(e.size()!=3||!validPath(id)||!QStringList{"file","directory","symlink","other"}.contains(kind))return {};
        QString bytes="—";
        if(kind=="file"){
            bytes=e.value("bytes").toString();bool ok=false;auto n=bytes.toULongLong(&ok);
            if(!ok||QString::number(n)!=bytes)return {};
            bytes+=" B";
        }else if(!e.value("bytes").isNull())return {};
        auto name=display(id);
        return {{"id",id},{"name",name.section('/',-1)},{"path",name},{"kind",kind},{"size",bytes}};
    }
    void navigate(const QString &next){if(!canSelect()||!validPath(next))return;if(next!=current){history=history.mid(0,cursor+1);history.append(next);if(history.size()>128)history.removeFirst();cursor=history.size()-1;current=next;}list();}
    void list(){send("list",current);}
    void send(const QString &op,const QString &path,const QString &query={}){
        if(running||!validPath(path)||(state!="sample"&&state!="active"))return;
        if(state=="active"&&(!approvalClock.isValid()||approvalClock.elapsed()>=30*60*1000)){closeLocal("Folder access expired");return;}
        operation=op;target=path;info.clear();if(op!="inspect"){rows.clear();resetSelection();}
        QJsonObject body{{"version",1},{"operation",op},{"provider",state=="active"?"p-"+label:"sample-local"},{"grant",state=="active"?"g-"+label:"sample-read"},{"path_hex",path}};
        if(op!="inspect"){body["include_hidden"]=false;body["entries"]=64;body["scanned"]=10000;body["depth"]=op=="list"?0:16;}
        if(op=="search")body["query"]=query;
        request=QJsonDocument(body).toJson(QJsonDocument::Compact);
        if(request.size()>16384){message="Invalid request";emit changed();return;}
        output.clear();failed=false;running=true;message=state=="active"?"Loading local metadata…":"Loading sample metadata…";emit changed();
        if(state=="active")localWrite("REQUEST "+request);else {timer.start();process.start();}
    }
    void collect(){auto chunk=process.readAllStandardOutput();if(output.size()+chunk.size()>1048576){failed=true;process.kill();return;}output+=chunk;}
    void complete(bool ok){
        if(!running)return;
        timer.stop();running=false;
        QJsonParseError error;auto doc=QJsonDocument::fromJson(output,&error);auto result=doc.object();
        bool accepted=false;
        if(ok&&error.error==QJsonParseError::NoError&&result.value("version")==1&&result.value("status")=="ok"){
            if(operation=="inspect"){
                auto e=entry(result.value("entry"));if(!e.isEmpty()&&e.value("id")==target){info=e;message="Metadata only";accepted=true;}
            }else if(result.value("entries").isArray()&&result.value("entries").toArray().size()<=64&&result.value("incomplete").isBool()){
                QVariantList staged;QSet<QString> seen;bool valid=true;
                for(const auto &item:result.value("entries").toArray()){
                    auto e=entry(item);auto id=e.value("id").toString();
                    if(e.isEmpty()||seen.contains(id)||id==target||(target!="2e"&&!id.startsWith(target+"2f"))){valid=false;break;}
                    const auto raw=QByteArray::fromHex(id.toLatin1());
                    const auto base=QByteArray::fromHex(target.toLatin1());
                    const auto relative=target=="2e"?raw:raw.mid(base.size()+1);
                    const auto parts=relative.split('/');
                    if((operation=="list"&&parts.size()!=1)||(operation=="search"&&parts.size()>17)){valid=false;break;}
                    for(const auto &part:parts)if(part.startsWith('.')){valid=false;break;}
                    if(!valid)break;
                    seen.insert(id);staged.append(e);
                }
                if(valid){rows=staged;sortRows();message=QString::number(rows.size())+" items"+(result.value("incomplete").toBool()?" · incomplete":"");accepted=true;}
            }
        }
        if(!accepted){info.clear();if(operation!="inspect")rows.clear();message=(ok&&result.value("code")=="denied")?"Access denied":(state=="active"?"Local metadata unavailable":"Sample metadata unavailable");}
        output.clear();emit changed();emit finished();
    }
};

int main(int argc,char **argv){
    QGuiApplication app(argc,argv);
    QQuickStyle::setStyle("Basic");
    app.setDesktopFileName("com.goreecloud.files");
    const QIcon approvedIcon(":/identity/app-icon.svg");
    if(approvedIcon.isNull()||approvedIcon.pixmap(32,32).isNull())return 1;
    app.setWindowIcon(approvedIcon);
    const auto args=app.arguments();bool gridSmoke=args.size()==3&&args[1]=="--grid-smoke";bool smoke=args.size()==3&&(args[1]=="--smoke"||gridSmoke);
    bool sessionSmoke=args.size()==3&&args[1]=="--session-smoke";
    bool keySmoke=args.size()==3&&args[1]=="--keyboard-smoke";
    bool tabSmoke=args.size()==3&&args[1]=="--tabs-smoke";
    if(args.size()!=1&&!smoke&&!sessionSmoke&&!keySmoke&&!tabSmoke)return 2;
    Browser browser; QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty("browser",&browser);
    engine.load(QUrl("qrc:/Main.qml"));
    if(engine.rootObjects().isEmpty())return 1;
    auto window=qobject_cast<QQuickWindow*>(engine.rootObjects().first());if(!window)return 1;
    window->setIcon(approvedIcon);
    if(smoke){
        if(!Browser::selectionArithmeticCheck())return 1;
        auto gridChoice=window->findChild<QObject*>("gridChoice");
        auto listChoice=window->findChild<QObject*>("listChoice");
        auto gridView=window->findChild<QObject*>("nativeGrid");
        auto listView=window->findChild<QObject*>("nativeList");
        if(!gridChoice||!listChoice||!gridView||!listView)return 1;
        auto phase=std::make_shared<int>(0);
        QObject::connect(&browser,&Browser::finished,&app,[&,phase,gridChoice,listChoice,gridView,listView]{
            const auto rows=browser.entries();
            auto find=[&](const QString &name){for(int i=0;i<rows.size();i++)if(rows[i].toMap().value("name")==name)return i;return -1;};
            bool ok=false;switch((*phase)++){
            case 0:ok=rows.size()==10&&find("raw-\\xff")>=0&&find(".hidden-example")<0&&find("Sample link")>=0;
                if(ok){
                    const auto rawId=rows[find("raw-\\xff")].toMap().value("id").toString();
                    browser.select(rawId,true);
                    browser.select("not-a-visible-id",true);
                    ok=browser.selectedIds()==QStringList{rawId}&&browser.selectionSummary()=="1 selected · 3 B known";
                    browser.sort("size");ok=ok&&browser.selectedIds()==QStringList{rawId};
                    browser.selectShown();ok=ok&&browser.selectedIds().size()==10&&browser.selectionSummary()=="10 selected · 51128 B known · 6 unknown sizes";
                    browser.clearSelection();browser.sort("name");
                    browser.select(rawId,true);
                    ok=ok&&browser.selectedIds().size()==1;
                    qInfo()<<"PASS native visible selection and sorting";
                }
                if(ok)QTimer::singleShot(0,&app,[&,i=find("Documents")]{browser.open(i);});
                break;
            case 1:ok=browser.location()=="Documents"&&find("Reference")>=0&&browser.selectedIds().isEmpty();
                if(ok)QTimer::singleShot(0,&app,[&]{browser.search("PDF");});
                break;
            case 2:ok=rows.size()==2&&find("Guide.pdf")>=0&&browser.selectedIds().isEmpty();
                if(ok)browser.selectShown();
                if(ok)QTimer::singleShot(0,&app,[&,i=find("Guide.pdf")]{browser.inspect(i);});
                break;
            case 3:ok=browser.details().value("size")=="943182 B"&&browser.selectedIds().size()==2;
                ok=ok&&QMetaObject::invokeMethod(gridChoice,"click")&&window->property("gridMode").toBool()&&gridView->property("visible").toBool()&&!listView->property("visible").toBool()&&browser.selectedIds().size()==2&&browser.details().value("size")=="943182 B";
                ok=ok&&QMetaObject::invokeMethod(listChoice,"click")&&!window->property("gridMode").toBool()&&listView->property("visible").toBool();
                browser.clearSelection();ok=ok&&browser.details().value("size")=="943182 B";
                if(ok)QTimer::singleShot(0,&app,[&]{browser.home();});
                break;
            case 4:ok=rows.size()==10&&browser.canBack()&&browser.selectedIds().isEmpty();
                if(ok)QTimer::singleShot(200,&app,[&]{if(gridSmoke){window->setProperty("gridMode",true);browser.selectShown();} QTimer::singleShot(200,&app,[&]{auto image=window->grabWindow();if(image.isNull()||!image.save(args[2]))app.exit(1);else {qInfo()<<"PASS native Qt Quick render, browse, search, inspect, byte paths, hidden exclusion";app.exit(0);}});});
                break;
            default:break;
            }
            if(!ok){qCritical()<<"Native smoke failed at phase"<<*phase<<browser.status();app.exit(1);}
        });
        QTimer::singleShot(20000,&app,[&]{app.exit(1);});
    }
    if(keySmoke){
        QObject::connect(&browser,&Browser::finished,&app,[&]{
            if(browser.entries().size()!=10){app.exit(1);return;}
            QTimer::singleShot(100,&app,[&]{
                auto list=window->findChild<QQuickItem*>("nativeList");
                auto grid=window->findChild<QQuickItem*>("nativeGrid");
                auto search=window->findChild<QQuickItem*>("fileSearch");
                if(!list||!grid||!search){app.exit(1);return;}
                auto key=[&](int code,Qt::KeyboardModifiers mods=Qt::NoModifier){
                    QKeyEvent press(QEvent::KeyPress,code,mods);
                    QCoreApplication::sendEvent(window,&press);
                    QKeyEvent release(QEvent::KeyRelease,code,mods);
                    QCoreApplication::sendEvent(window,&release);
                };
                list->forceActiveFocus();
                key(Qt::Key_Home);key(Qt::Key_Down,Qt::ShiftModifier);key(Qt::Key_Down,Qt::ShiftModifier);
                bool ok=browser.cursorIndex()==2&&browser.selectedIds().size()==3;
                key(Qt::Key_Up,Qt::ShiftModifier);
                ok=ok&&browser.cursorIndex()==1&&browser.selectedIds().size()==2;
                key(Qt::Key_Space);ok=ok&&browser.selectedIds().size()==1;
                key(Qt::Key_A,Qt::ControlModifier);ok=ok&&browser.selectedIds().size()==10;
                browser.clearSelection();browser.toggleCursor();
                search->forceActiveFocus();search->setProperty("text","fixture query");
                key(Qt::Key_A,Qt::ControlModifier);
                ok=ok&&browser.selectedIds().size()==1&&search->property("selectedText")=="fixture query";
                search->setProperty("text","");
                list->forceActiveFocus();key(Qt::Key_Escape);
                ok=ok&&browser.selectedIds().isEmpty();
                key(Qt::Key_End);ok=ok&&browser.cursorIndex()==9;
                const auto id=browser.entries().at(9).toMap().value("id");
                browser.sort("size");ok=ok&&browser.cursorIndex()>=0&&browser.entries().at(browser.cursorIndex()).toMap().value("id")==id;
                window->setProperty("gridMode",true);grid->forceActiveFocus();
                key(Qt::Key_Home);key(Qt::Key_Right,Qt::ShiftModifier);
                ok=ok&&browser.cursorIndex()==1&&browser.selectedIds().size()==2;
                browser.moveCursor(64,true);ok=ok&&browser.selectedIds().size()==2;
                key(Qt::Key_Right,Qt::ShiftModifier);key(Qt::Key_Right,Qt::ShiftModifier);
                ok=ok&&browser.cursorIndex()==3&&browser.selectedIds().size()==4;
                if(!ok){qCritical()<<"Keyboard qualification failed"<<browser.cursorIndex()<<browser.selectedIds().size();app.exit(1);return;}
                const auto image=window->grabWindow();
                if(image.isNull()||!image.save(args[2])){app.exit(1);return;}
                qInfo()<<"PASS native keyboard events, anchored range contraction, focus isolation, exact identities, sort and grid";
                app.exit(0);
            });
        });
        QTimer::singleShot(20000,&app,[&]{app.exit(1);});
    }
    if(tabSmoke){
        auto phase=std::make_shared<int>(0);
        QObject::connect(&browser,&Browser::finished,&app,[&,phase]{
            bool ok=false;
            auto next=[&](auto action){QTimer::singleShot(0,&app,action);};
            switch((*phase)++){
            case 0:
                ok=browser.tabCount()==1&&browser.location()=="Home"&&browser.entries().size()==10;
                if(ok)next([&]{browser.place("Documents");});
                break;
            case 1:
                ok=browser.location()=="Documents"&&browser.canBack();
                if(ok)next([&]{browser.selectShown();browser.sort("type");browser.newTab();});
                break;
            case 2:
                ok=browser.tabCount()==2&&browser.activeTab()==1&&browser.location()=="Documents"&&!browser.canBack()&&browser.selectedIds().isEmpty()&&browser.sortMode()=="type";
                if(ok)next([&]{browser.place("Pictures");});
                break;
            case 3:
                ok=browser.location()=="Pictures"&&browser.canBack()&&browser.tabTitles()==QStringList{"Documents","Pictures"};
                if(ok)next([&]{browser.sort("size");browser.switchTab(0);});
                break;
            case 4:
                ok=browser.location()=="Documents"&&browser.canBack()&&browser.sortMode()=="type"&&browser.selectedIds().isEmpty();
                if(ok)next([&]{browser.back();});
                break;
            case 5:
                ok=browser.location()=="Home"&&browser.canForward()&&browser.tabTitles()==QStringList{"Home","Pictures"};
                if(ok)next([&]{browser.switchTab(1);});
                break;
            case 6:
                ok=browser.location()=="Pictures"&&browser.canBack()&&browser.sortMode()=="size"&&browser.tabCount()==2;
                if(ok)next([&]{browser.closeTab();});
                break;
            case 7:
                ok=browser.location()=="Home"&&browser.canForward()&&browser.tabCount()==1&&browser.activeTab()==0;
                if(ok)next([&]{browser.closeTab();browser.switchTab(-1);browser.switchTab(99);browser.newTab();browser.switchTab(0);});
                break;
            default:
                ok=browser.tabCount()==2&&browser.activeTab()==1&&browser.location()=="Home"&&!browser.canBack()&&!browser.canForward();
                if(*phase<=14){
                    ok=browser.tabCount()==*phase-7&&browser.activeTab()==browser.tabCount()-1&&browser.location()=="Home";
                    if(ok)next([&]{browser.newTab();});
                }else if(ok||browser.tabCount()==8){
                    ok=browser.tabCount()==8&&browser.activeTab()==7;
                    browser.newTab();ok=ok&&browser.tabCount()==8&&!browser.busy();
                    if(ok)QTimer::singleShot(100,&app,[&]{
                        auto image=window->grabWindow();
                        if(image.isNull()||!image.save(args[2])){app.exit(1);return;}
                        qInfo()<<"PASS tabs independent history, ordering, selection clearing, busy refusal and close lifecycle";
                        app.exit(0);
                    });
                }
                break;
            }
            if(!ok){qCritical()<<"Tab smoke failed at phase"<<*phase;app.exit(1);}
        });
        QTimer::singleShot(20000,&app,[&]{app.exit(1);});
    }
    std::unique_ptr<QTemporaryDir> fixture;
    if(sessionSmoke){
        fixture=std::make_unique<QTemporaryDir>();
        if(!fixture->isValid())return 1;
        QFile file(fixture->filePath("local-fixture.txt"));if(!file.open(QIODevice::WriteOnly)||file.write("fixture")!=7)return 1;file.close();
        auto phase=std::make_shared<int>(0);
        QObject::connect(&browser,&Browser::changed,&app,[&,phase]{
            if(*phase==0&&browser.sessionState()=="prepared"){
                if(!browser.entries().isEmpty()){app.exit(1);return;}
                browser.newTab();browser.switchTab(0);
                if(browser.tabCount()!=1||browser.sessionState()!="prepared"){app.exit(1);return;}
                *phase=1;QTimer::singleShot(0,&app,[&]{browser.approveFolder();});
            }else if(*phase==1&&browser.sessionState()=="active"&&!browser.busy()){
                if(browser.entries().size()!=1||browser.entries().first().toMap().value("name")!="local-fixture.txt"){app.exit(1);return;}
                browser.selectShown();if(browser.selectedIds().size()!=1||browser.selectionSummary()!="1 selected · 7 B known"){app.exit(1);return;}
                *phase=2;QTimer::singleShot(0,&app,[&]{browser.inspect(0);});
            }else if(*phase==2&&!browser.busy()&&browser.details().value("size")=="7 B"){
                *phase=3;
                QTimer::singleShot(0,&app,[&]{browser.newTab();});
            }else if(*phase==3&&!browser.busy()&&browser.tabCount()==2){
                *phase=4;
                QTimer::singleShot(200,&app,[&]{
                    auto image=window->grabWindow();if(image.isNull()||!image.save(args[2])){app.exit(1);return;}
                    browser.revokeFolder();
                    if(browser.sessionState()!="closed"||!browser.entries().isEmpty()||!browser.details().isEmpty()||!browser.selectedIds().isEmpty()||browser.cursorIndex()!=-1||browser.tabCount()!=1||browser.activeTab()!=0||browser.tabTitles()!=QStringList{"No folder"}){app.exit(1);return;}
                    qInfo()<<"PASS native prepared/approved discovery and revocation clears metadata";app.exit(0);
                });
            }
        });
        QTimer::singleShot(20000,&app,[&]{app.exit(1);});
        QTimer::singleShot(0,&browser,[&]{browser.prepareFolder(QUrl::fromLocalFile(fixture->path()));});
    }else QTimer::singleShot(0,&browser,&Browser::refresh);
    return app.exec();
}
#include "main.moc"
