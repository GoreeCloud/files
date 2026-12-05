// SPDX-License-Identifier: GPL-3.0-or-later
#include <QGuiApplication>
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
#include <QStringDecoder>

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
    }
    ~Browser() override { if(process.state()!=QProcess::NotRunning){process.kill();process.waitForFinished(1000);} }
    QVariantList entries() const{return rows;}
    QString location()const{return current=="2e"?"Home":display(current);}
    QString status()const{return message;}
    QVariantMap details()const{return info;}
    bool busy()const{return running;}
    bool canBack()const{return cursor>0;}
    bool canForward()const{return cursor+1<history.size();}
    bool canUp()const{return current!="2e";}
    Q_INVOKABLE void home(){navigate("2e");}
    Q_INVOKABLE void place(const QString &name){if(QStringList{"Documents","Pictures","Downloads","Projects","Empty"}.contains(name))navigate(QString::fromLatin1(name.toUtf8().toHex()));}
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
private:
    QProcess process; QTimer timer; QByteArray output,request;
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
        QStringDecoder decode(QStringDecoder::Utf8,QStringDecoder::Flag::Stateless);
        QString decoded=decode(raw);
        if(decode.hasError()){QString out;for(unsigned char b:raw){if(b>=32&&b<=126&&b!=92)out+=QChar(b);else out+=QString("\\x%1").arg(b,2,16,QChar('0'));}return out;}
        QString out;for(auto c:decoded){auto cat=c.category();if(c=='\\')out+="\\\\";else if(cat==QChar::Other_Control||cat==QChar::Other_Format||cat==QChar::Separator_Line||cat==QChar::Separator_Paragraph)out+=QString("\\u{%1}").arg(static_cast<unsigned int>(c.unicode()),0,16);else out+=c;}return out;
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
    void navigate(const QString &next){if(running||!validPath(next))return;if(next!=current){history=history.mid(0,cursor+1);history.append(next);if(history.size()>128)history.removeFirst();cursor=history.size()-1;current=next;}list();}
    void list(){send("list",current);}
    void send(const QString &op,const QString &path,const QString &query={}){
        if(running||!validPath(path))return;
        operation=op;target=path;info.clear();if(op!="inspect")rows.clear();
        QJsonObject body{{"version",1},{"operation",op},{"provider","sample-local"},{"grant","sample-read"},{"path_hex",path}};
        if(op!="inspect"){body["include_hidden"]=false;body["entries"]=64;body["scanned"]=10000;body["depth"]=op=="list"?0:16;}
        if(op=="search")body["query"]=query;
        request=QJsonDocument(body).toJson(QJsonDocument::Compact);
        if(request.size()>16384){message="Invalid request";emit changed();return;}
        output.clear();failed=false;running=true;message="Loading sample metadata…";emit changed();
        timer.start();process.start();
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
                if(valid){std::sort(staged.begin(),staged.end(),[](const QVariant &a,const QVariant &b){
                    const auto x=a.toMap(),y=b.toMap();
                    const bool xd=x.value("kind")=="directory",yd=y.value("kind")=="directory";
                    if(xd!=yd)return xd;
                    const int cmp=QString::compare(x.value("name").toString(),y.value("name").toString(),Qt::CaseInsensitive);
                    return cmp==0?x.value("id").toString()<y.value("id").toString():cmp<0;
                });rows=staged;message=QString::number(rows.size())+" items"+(result.value("incomplete").toBool()?" · incomplete":"");accepted=true;}
            }
        }
        if(!accepted){info.clear();if(operation!="inspect")rows.clear();message=(ok&&result.value("code")=="denied")?"Access denied":"Sample metadata unavailable";}
        output.clear();emit changed();emit finished();
    }
};

int main(int argc,char **argv){
    QGuiApplication app(argc,argv);
    QQuickStyle::setStyle("Basic");
    const auto args=app.arguments();bool smoke=args.size()==3&&args[1]=="--smoke";
    if(args.size()!=1&&!smoke)return 2;
    Browser browser; QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty("browser",&browser);
    engine.load(QUrl("qrc:/Main.qml"));
    if(engine.rootObjects().isEmpty())return 1;
    auto window=qobject_cast<QQuickWindow*>(engine.rootObjects().first());if(!window)return 1;
    if(smoke){
        auto phase=std::make_shared<int>(0);
        QObject::connect(&browser,&Browser::finished,&app,[&,phase]{
            const auto rows=browser.entries();
            auto find=[&](const QString &name){for(int i=0;i<rows.size();i++)if(rows[i].toMap().value("name")==name)return i;return -1;};
            bool ok=false;switch((*phase)++){
            case 0:ok=rows.size()==10&&find("raw-\\xff")>=0&&find(".hidden-example")<0&&find("Sample link")>=0;
                if(ok)QTimer::singleShot(0,&app,[&,i=find("Documents")]{browser.open(i);});
                break;
            case 1:ok=browser.location()=="Documents"&&find("Reference")>=0;
                if(ok)QTimer::singleShot(0,&app,[&]{browser.search("PDF");});
                break;
            case 2:ok=rows.size()==2&&find("Guide.pdf")>=0;
                if(ok)QTimer::singleShot(0,&app,[&,i=find("Guide.pdf")]{browser.inspect(i);});
                break;
            case 3:ok=browser.details().value("size")=="943182 B";
                if(ok)QTimer::singleShot(0,&app,[&]{browser.home();});
                break;
            case 4:ok=rows.size()==10&&browser.canBack();
                if(ok)QTimer::singleShot(200,&app,[&]{auto image=window->grabWindow();if(image.isNull()||!image.save(args[2]))app.exit(1);else {qInfo()<<"PASS native Qt Quick render, browse, search, inspect, byte paths, hidden exclusion";app.exit(0);}});
                break;
            default:break;
            }
            if(!ok){qCritical()<<"Native smoke failed at phase"<<*phase<<browser.status();app.exit(1);}
        });
        QTimer::singleShot(20000,&app,[&]{app.exit(1);});
    }
    QTimer::singleShot(0,&browser,&Browser::refresh);
    return app.exec();
}
#include "main.moc"
